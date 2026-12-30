// The proxy resolves its own account credentials. Only the local client key is shown to users.
use crate::{engine::DEFAULT_GPT, gateway, lang::Lang};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::*,
};

#[derive(Clone)]
pub struct Session {
    pub api: String,
    pub management: String,
    pub port: u16,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Query {
    Usage,
    Models,
    Test,
}
impl Session {
    fn management(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/v0/management/{path}", self.port)
    }
    pub fn accounts(&self) -> Result<Value> {
        Ok(gateway::agent(6)
            .get(self.management("auth-files"))
            .header("Authorization", format!("Bearer {}", self.management))
            .call()?
            .body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_json()?)
    }
    fn usage(&self, l: &Lang) -> Result<String> {
        let data = self.accounts()?;
        let mut accounts = data["files"]
            .as_array()
            .context("account.failed")?
            .iter()
            .filter(|a| {
                (a["type"] == "codex" || a["provider"] == "codex") && a["disabled"] != true
            });
        let acct = accounts.next().context("account.authRequired")?;
        ensure!(accounts.next().is_none(), "account.failed");
        let index = acct["auth_index"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("account.authRequired")?;
        let mut headers = json!({"Authorization":"Bearer $TOKEN$","Accept":"application/json","Cache-Control":"no-cache"});
        if let Some(id) = acct["id_token"]["chatgpt_account_id"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            headers["Chatgpt-Account-Id"] = json!(id);
        }
        let envelope:Value=gateway::agent(20).post(self.management("api-call"))
            .header("Authorization",format!("Bearer {}",self.management))
            .send_json(json!({"auth_index":index,"method":"GET","url":"https://chatgpt.com/backend-api/wham/usage","header":headers}))?
            .body_mut().with_config().limit(1024*1024).read_json()?;
        ensure!(envelope["status_code"] == 200, "account.failed");
        let body = serde_json::from_str(envelope["body"].as_str().context("account.failed")?)?;
        Ok(report(&body, l))
    }
    pub fn query(&self, op: Query, l: &Lang) -> Result<String> {
        if op == Query::Usage {
            return self.usage(l);
        }
        let start = Instant::now();
        let auth = format!("Bearer {}", self.api);
        let url = format!("http://127.0.0.1:{}/v1", self.port);
        let client = gateway::agent(25);
        if op == Query::Models {
            let body: Value = client
                .get(format!("{url}/models"))
                .header("Authorization", auth)
                .call()?
                .body_mut()
                .read_json()?;
            let models = body["data"]
                .as_array()
                .context("account.failed")?
                .iter()
                .filter_map(|v| v["id"].as_str())
                .collect::<Vec<_>>();
            ensure!(models.contains(&DEFAULT_GPT), "account.modelMissing");
            return Ok(format!(
                "{}  ·  {} ms\r\n\r\n{}",
                l.t("account.modelsOk"),
                start.elapsed().as_millis(),
                models.join("\r\n")
            ));
        }
        let body:Value=client.post(format!("{url}/chat/completions")).header("Authorization",auth)
            .send_json(json!({"model":DEFAULT_GPT,"reasoning_effort":"low","stream":false,"messages":[{"role":"user","content":"Reply with exactly OK."}]}))?
            .body_mut().read_json()?;
        let choice = &body["choices"][0];
        ensure!(
            choice["finish_reason"] == "stop"
                && choice["message"]["content"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()),
            "account.failed"
        );
        let model = body["model"].as_str().context("account.failed")?;
        Ok(format!(
            "{}\r\n\r\n{model}  ·  {} ms",
            l.t("account.testOk"),
            start.elapsed().as_millis()
        ))
    }
}
fn reset(seconds: u64) -> Option<String> {
    if !(1..=253402300799).contains(&seconds) {
        return None;
    }
    let ticks = (seconds + 11644473600) * 10_000_000;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: both output structures are live and null selects the Windows local time zone.
    unsafe {
        if FileTimeToSystemTime(&file, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
    }
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
    ))
}
fn report(data: &Value, l: &Lang) -> String {
    let mut lines = Vec::new();
    let mut append = |title: &str, rate: &Value| {
        for key in ["primary_window", "secondary_window"] {
            let win = &rate[key];
            if !win.is_object() {
                continue;
            }
            let duration = win["limit_window_seconds"]
                .as_u64()
                .filter(|s| *s > 0)
                .map_or_else(
                    || l.t("account.periodUnknown").to_owned(),
                    |s| {
                        let (unit, key) = [
                            (86400, "account.days"),
                            (3600, "account.hours"),
                            (60, "account.minutes"),
                            (1, "account.seconds"),
                        ]
                        .into_iter()
                        .find(|(n, _)| s % n == 0)
                        .unwrap();
                        l.tip(key, &(s / unit).to_string())
                    },
                );
            let remaining = win["used_percent"]
                .as_f64()
                .filter(|n| (0.0..=100.0).contains(n))
                .map_or_else(
                    || l.t("account.remainingUnknown").to_owned(),
                    |used| l.tip("account.remaining", &format!("{:.1}", 100. - used)),
                );
            let date = win["reset_at"].as_u64().and_then(reset).map_or_else(
                || l.t("account.resetUnknown").to_owned(),
                |s| l.tip("account.resets", &s),
            );
            lines.push(format!("{title}  ·  {duration}\r\n{remaining}     {date}"));
        }
    };
    append("Codex", &data["rate_limit"]);
    if let Some(extra) = data["additional_rate_limits"].as_array() {
        for bucket in extra.iter().take(16) {
            let title: String = bucket["limit_name"]
                .as_str()
                .or_else(|| bucket["metered_feature"].as_str())
                .unwrap_or("Codex")
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect();
            append(&title, &bucket["rate_limit"]);
        }
    }
    if lines.is_empty() {
        l.t("account.usageEmpty").into()
    } else {
        lines.join("\r\n\r\n")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_router_routes_queries_separately() -> Result<()> {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let session = Session {
            api: "fake-local".into(),
            management: "fake-management".into(),
            port: server.server_addr().to_ip().unwrap().port(),
        };
        let worker = std::thread::spawn(move || {
            for (path, reply) in [
                (
                    "/v0/management/auth-files",
                    json!({"files":[{"type":"codex","auth_index":"sample"}]}),
                ),
                (
                    "/v0/management/api-call",
                    json!({"status_code":200,"body":json!({"rate_limit":{"primary_window":{"used_percent":36}}}).to_string()}),
                ),
                ("/v1/models", json!({"data":[{"id":DEFAULT_GPT}]})),
                (
                    "/v1/chat/completions",
                    json!({"model":DEFAULT_GPT,"choices":[{"finish_reason":"stop","message":{"content":"OK"}}]}),
                ),
            ] {
                let mut req = server
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                assert_eq!(req.url(), path);
                let key = if path.starts_with("/v0/") {
                    "Bearer fake-management"
                } else {
                    "Bearer fake-local"
                };
                assert!(
                    req.headers()
                        .iter()
                        .any(|h| h.field.equiv("Authorization") && h.value.as_str() == key)
                );
                if path.ends_with("api-call") {
                    let data: Value = serde_json::from_reader(req.as_reader()).unwrap();
                    assert_eq!(data["method"], "GET");
                    assert_eq!(data["header"]["Authorization"], "Bearer $TOKEN$");
                }
                req.respond(tiny_http::Response::from_string(reply.to_string()))
                    .unwrap();
            }
        });
        let l = Lang::new("ko");
        assert!(session.query(Query::Usage, &l)?.contains("64.0%"));
        assert!(session.query(Query::Models, &l)?.contains(DEFAULT_GPT));
        assert!(
            session
                .query(Query::Test, &l)?
                .contains(l.t("account.testOk"))
        );
        worker.join().unwrap();
        Ok(())
    }
    #[test]
    fn remaining_and_reset_are_not_guessed() {
        let l = Lang::new("ko");
        let v = json!({"rate_limit":{"primary_window":{"used_percent":32.5,"limit_window_seconds":18000,"reset_at":1760000000},"secondary_window":{"used_percent":110,"limit_window_seconds":604800}},"additional_rate_limits":[{"limit_name":"Fast","rate_limit":{"primary_window":{"used_percent":99}}}]});
        let out = report(&v, &l);
        for s in [
            "67.5%",
            "5시간",
            "2025-",
            "7일",
            "Fast",
            "1.0%",
            l.t("account.remainingUnknown"),
        ] {
            assert!(out.contains(s), "{out}")
        }
        assert_eq!(report(&json!({}), &l), l.t("account.usageEmpty"));
    }
}
