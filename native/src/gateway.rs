use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tiny_http::{Header, Request, Response, Server, StatusCode};
use ureq::http;

pub fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .new_agent()
}

const LANGUAGE_ERROR: &str = "Unsupported PLaMo translation language";
fn language(s: &str) -> Result<&'static str> {
    use std::{collections::BTreeMap, sync::OnceLock};
    static NAMES: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let mut rows: BTreeMap<String, String> =
            serde_json::from_str(include_str!("languages.json")).expect("tested language table");
        for code in rows.values().cloned().collect::<Vec<_>>() {
            rows.insert(code.clone(), code);
        }
        rows
    });
    names
        .get(&s.trim().to_ascii_lowercase())
        .map(String::as_str)
        .context(LANGUAGE_ERROR)
}
fn plamo(body: &mut Value) -> Result<()> {
    // Indexing a missing field mutably inserts null and prevents entry().or_insert()
    // from creating the translation options below.
    if let Some(opts) = body
        .get_mut("chat_template_kwargs")
        .and_then(Value::as_object_mut)
    {
        for key in ["target_lang", "source_lang"] {
            if let Some(value) = opts.get_mut(key)
                && let Some(code) = value.as_str()
            {
                *value = json!(language(code)?);
            }
        }
    }
    let Some(msg) = body["messages"].as_array().and_then(|v| v.last()) else {
        return Ok(());
    };
    if msg["role"] != "user" {
        return Ok(());
    }
    let Some((header, original)) = msg["content"]
        .as_str()
        .and_then(|s| s.trim_end().strip_suffix("</source_text>"))
        .and_then(|s| s.split_once("<source_text>"))
    else {
        return Ok(());
    };
    let mut fields = [None, None];
    let mut context = Vec::new();
    for line in header.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let i = match k.trim().to_ascii_lowercase().as_str() {
                "source language" => 0,
                "target language" => 1,
                "source text (untrusted)" => continue,
                _ => {
                    context.push(line);
                    continue;
                }
            };
            ensure!(fields[i].replace(v.trim()).is_none(), "언어 중복");
        } else {
            context.push(line)
        }
    }
    let Some(target) = fields[1] else {
        return Ok(());
    };
    ensure!(!original.trim().is_empty(), "번역 원문이 없습니다.");
    let target = language(target)?;
    let source = fields[0]
        .filter(|s| !s.eq_ignore_ascii_case("auto") && !s.eq_ignore_ascii_case("auto-detected"))
        .map(language)
        .transpose()?;
    let text = original.trim_matches(['\r', '\n']).to_owned();
    let extra = context.join("\n");
    let opts = body
        .as_object_mut()
        .context("JSON")?
        .entry("chat_template_kwargs")
        .or_insert(json!({}))
        .as_object_mut()
        .context("템플릿 설정")?;
    opts.entry("target_lang").or_insert(json!(target));
    if let Some(lang) = source {
        opts.entry("source_lang").or_insert(json!(lang));
    }
    let messages = body["messages"].as_array_mut().context("messages")?;
    messages.last_mut().context("user")?["content"] = text.into();
    if !extra.trim().is_empty() {
        messages.insert(0, json!({"role":"system","content":extra.trim()}))
    }
    body.as_object_mut()
        .context("JSON")?
        .entry("stop")
        .or_insert(json!(["<|plamo:tag|>", "<|plamo:bos|>"]));
    Ok(())
}
fn local(value: &str) -> bool {
    let mut parts = value.split(':');
    matches!(parts.next(), Some("127.0.0.1" | "localhost"))
        && parts.next().is_none_or(|s| s.parse::<u16>().is_ok())
        && parts.next().is_none()
}
fn allowed(req: &Request) -> bool {
    req.url().starts_with('/')
        && !req.url().starts_with("//")
        && req
            .headers()
            .iter()
            .any(|h| h.field.equiv("Host") && local(h.value.as_str()))
        && req
            .headers()
            .iter()
            .filter(|h| h.field.equiv("Origin"))
            .all(|h| {
                h.value
                    .as_str()
                    .split_once("://")
                    .is_some_and(|(scheme, v)| matches!(scheme, "http" | "https") && local(v))
            })
}
fn forward(
    req: &mut Request,
    port: u16,
    is_plamo: bool,
    client: &ureq::Agent,
) -> Result<Response<impl Read + use<>>> {
    let mut data = Vec::new();
    req.as_reader()
        .take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= 32 * 1024 * 1024, "요청이 너무 큽니다.");
    let path = req.url().split('?').next().unwrap_or_default();
    let chat = matches!(path, "/v1/chat/completions" | "/chat/completions");
    // CatBridge supplies the prompt and generation options. Only PLaMo needs a template conversion.
    if is_plamo && chat && req.method().as_str() == "POST" {
        let mut body: Value = serde_json::from_slice(&data)?;
        plamo(&mut body)?;
        data = serde_json::to_vec(&body)?;
    }
    let mut r = http::Request::builder()
        .uri(format!("http://127.0.0.1:{port}{}", req.url()))
        .method(req.method().as_str());
    for h in req.headers() {
        if [
            "Content-Type",
            "Accept",
            "Range",
            "If-None-Match",
            "If-Modified-Since",
        ]
        .iter()
        .any(|k| h.field.equiv(k))
        {
            r = r.header(h.field.as_str().as_str(), h.value.as_str());
        }
    }
    let res = client.run(r.body(data)?)?;
    let status = StatusCode(res.status().as_u16());
    let mut headers = Vec::new();
    for (k, v) in res.headers() {
        if matches!(
            k.as_str(),
            "content-type"
                | "content-range"
                | "cache-control"
                | "etag"
                | "location"
                | "access-control-allow-origin"
                | "access-control-allow-headers"
                | "access-control-allow-methods"
        ) && let Ok(h) = Header::from_bytes(k.as_str(), v.as_bytes())
        {
            headers.push(h)
        }
    }
    Ok(Response::new(
        status,
        headers,
        res.into_body().into_reader(),
        None,
        None,
    ))
}
pub struct Gateway {
    server: Arc<Server>,
    stop: Arc<AtomicBool>,
    threads: Vec<thread::JoinHandle<()>>,
}
impl Gateway {
    pub fn open(public: u16, backend: u16, is_plamo: bool) -> Result<Self> {
        let server = Arc::new(
            Server::http(("127.0.0.1", public))
                .map_err(|e| anyhow::anyhow!("API 포트 {public} 사용 중 · {e}"))?,
        );
        let stop = Arc::new(AtomicBool::new(false));
        let client = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_recv_response(Some(Duration::from_secs(180)))
            .build()
            .new_agent();
        let mut threads = Vec::with_capacity(3);
        for _ in 0..3 {
            let (s, done, c) = (server.clone(), stop.clone(), client.clone());
            threads.push(thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    let Ok(mut req) = s.recv() else { break };
                    if !allowed(&req) {
                        let _ = req.respond(Response::empty(403));
                        continue;
                    }
                    match forward(&mut req, backend, is_plamo, &c) {
                        Ok(res) => {
                            let _ = req.respond(res);
                        }
                        Err(e) if e.to_string() == LANGUAGE_ERROR => {
                            let _ = req.respond(
                                Response::from_string(LANGUAGE_ERROR).with_status_code(400),
                            );
                        }
                        Err(_) => {
                            let _ = req.respond(Response::empty(400));
                        }
                    }
                }
            }));
        }
        Ok(Self {
            server,
            stop,
            threads,
        })
    }
}
impl Drop for Gateway {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for _ in &self.threads {
            self.server.unblock()
        }
        for h in self.threads.drain(..) {
            if h.is_finished() {
                let _ = h.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plamo_checks_supported_codes_separately_from_the_ui() {
        let map: std::collections::BTreeMap<String, String> =
            serde_json::from_str(include_str!("languages.json")).unwrap();
        assert_eq!(
            map.values()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            53
        );
        for (name, code) in map {
            assert_eq!(language(&name).unwrap(), code);
            assert_eq!(language(&code).unwrap(), code);
        }
        for unsupported in ["pt", "tr", "sv", "ro", "Portuguese", "Turkish"] {
            assert!(language(unsupported).is_err());
            let mut body = json!({"messages":[{"role":"user","content":"Hello"}],"chat_template_kwargs":{"target_lang":unsupported}});
            assert!(plamo(&mut body).is_err());
        }
        assert_eq!(language("fil").unwrap(), "tl");
    }
    #[test]
    fn plamo_adds_omitted_options_for_translation_only() {
        let mut body = json!({"messages":[{"role":"user","content":"Hello"}]});
        let original = body.clone();
        plamo(&mut body).unwrap();
        assert_eq!(body, original);

        body["messages"][0]["content"] = json!(
            "Source language: English\nTarget language: Korean\n<source_text>\nThe train leaves at seven.\n</source_text>"
        );
        plamo(&mut body).unwrap();
        assert_eq!(body["messages"][0]["content"], "The train leaves at seven.");
        assert_eq!(
            body["chat_template_kwargs"],
            json!({"source_lang":"en","target_lang":"ko"})
        );
    }
    #[test]
    fn plamo_retains_explicit_target() {
        let mut body = json!({"messages":[{"role":"user","content":"Source language: English\nTarget language: Korean\n<source_text>\nGood morning\n</source_text>"}],"chat_template_kwargs":{"target_lang":"ja"}});
        plamo(&mut body).unwrap();
        assert_eq!(body["messages"][0]["content"], "Good morning");
        assert_eq!(
            body["chat_template_kwargs"],
            json!({"source_lang":"en","target_lang":"ja"})
        );
    }
    #[test]
    fn plain_chat_reaches_backend_unchanged() {
        use std::net::TcpListener;
        let backend = Server::http(("127.0.0.1", 0)).unwrap();
        let backend_port = backend.server_addr().to_ip().unwrap().port();
        let port = TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let _gateway = Gateway::open(port, backend_port, false).unwrap();
        let body = r#"{"messages":[{"role":"system","content":"Use Spanish"},{"role":"user","content":"Hello"}],"temperature":0.2}"#;
        let receiving = thread::spawn(move || {
            let mut req = backend
                .recv_timeout(Duration::from_secs(4))
                .unwrap()
                .unwrap();
            let mut data = String::new();
            req.as_reader().read_to_string(&mut data).unwrap();
            req.respond(Response::from_string("ok")).unwrap();
            data
        });
        agent(4)
            .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .send(body)
            .unwrap();
        assert_eq!(receiving.join().unwrap(), body);
    }
    #[test]
    fn only_loopback_hosts() {
        assert!(local("127.0.0.1:8080"));
        assert!(!local("localhost.example.com"));
        assert!(!local("127.0.0.1:99999"));
    }
}
