// Registered public client shared with the Windows launcher. No client secret.
use crate::{gateway, install::Task, platform};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tiny_http::{Method, Response, Server};
const CLIENT: &str = "b5a9b43f-5d3d-4379-b729-e9033aee4c88";
fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("anis.loginFailed"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn callback(path: &str, state: &str) -> Option<Result<String>> {
    let query = path.strip_prefix("/auth/callback?")?;
    let mut received = None;
    let mut code = None;
    let mut declined = false;
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "state" if received.is_none() => received = Some(value),
            "code" if code.is_none() => code = Some(value),
            "state" | "code" => return None,
            "error" => declined = true,
            _ => {}
        }
    }
    if received.as_deref() != Some(state) {
        return None;
    }
    Some(if declined {
        Err(anyhow::anyhow!("account.loginDeclined"))
    } else {
        code.filter(|s| !s.is_empty() && s.len() <= 4096)
            .map(|s| s.into_owned())
            .context("anis.loginFailed")
    })
}
pub fn login(task: &Task) -> Result<String> {
    task.check()?;
    let server = Server::http("127.0.0.1:0").map_err(|_| anyhow::anyhow!("anis.loginFailed"))?;
    let host = server
        .server_addr()
        .to_ip()
        .context("anis.loginFailed")?
        .to_string();
    let uri = format!("http://{host}/auth/callback");
    let state = random()?;
    let verifier = random()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let query = form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("client_id", CLIENT),
            ("redirect_uri", &uri),
            ("response_type", "code"),
            ("scope", "gated-repos"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ])
        .finish();
    task.progress("anis.login");
    platform::open(
        std::ptr::null_mut(),
        &format!("https://huggingface.co/oauth/authorize?{query}"),
    )?;
    let start = Instant::now();
    let code = loop {
        task.check()?;
        if start.elapsed() > Duration::from_secs(300) {
            bail!("account.connectionTimeout")
        }
        let Some(req) = server.recv_timeout(Duration::from_millis(200))? else {
            continue;
        };
        if req.method() == &Method::Get
            && req
                .headers()
                .iter()
                .any(|h| h.field.equiv("Host") && h.value.as_str() == host)
            && let Some(result) = callback(req.url(), &state)
        {
            let _ =
                req.respond(Response::from_string("Cat Loader").with_header(
                    tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap(),
                ));
            break result?;
        }
        let _ = req.respond(Response::empty(404));
    };
    drop(server);
    task.check()?;
    let body: serde_json::Value = gateway::agent(20)
        .post("https://huggingface.co/oauth/token")
        .send_form([
            ("grant_type", "authorization_code"),
            ("client_id", CLIENT),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", &uri),
        ])
        .context("anis.loginFailed")?
        .body_mut()
        .with_config()
        .limit(65536)
        .read_json()
        .context("anis.loginFailed")?;
    let token = body["access_token"].as_str().context("anis.loginFailed")?;
    ensure!(
        !token.is_empty()
            && token.len() <= 4096
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b)),
        "anis.loginFailed"
    );
    Ok(token.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_is_bound_to_this_login() {
        assert!(callback("/auth/callback?state=A&code=abc", "B").is_none());
        assert!(callback("/auth/callback?state=A&state=B&code=abc", "A").is_none());
        assert!(
            callback("/auth/callback?state=B&error=denied", "B")
                .unwrap()
                .is_err()
        );
        assert_eq!(
            callback("/auth/callback?state=A&code=a%2Bb", "A")
                .unwrap()
                .unwrap(),
            "a+b"
        );
    }
}
