use crate::{
    catalog::{Catalog, Locations, Options},
    engine::{self, AccountAction, Launch},
    gateway,
    install::{Event, Task},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    net::TcpListener,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

fn port() -> Result<u16> {
    Ok(TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}
pub fn probe(
    root: &Path,
    all: bool,
    folders: impl Iterator<Item = std::path::PathBuf>,
) -> Result<()> {
    let mut paths = Locations::new(root.to_owned())?;
    paths
        .folders
        .extend(folders.filter(|path| path.is_absolute() && path.is_dir()));
    let c = Catalog::load()?;
    let (tx, rx) = mpsc::channel();
    let task = Task {
        tx,
        cancel: Arc::new(AtomicBool::new(false)),
    };
    let router_port = port()?;
    engine::account(&paths, &task, AccountAction::Check, router_port)?;
    let _released = TcpListener::bind(("127.0.0.1", router_port))?;
    drop(rx);
    let mut report = json!({"router":engine::ROUTER,"account":"empty","authenticatedList":true,"unauthorizedRejected":true,"llama":c.runtime.version,"runs":[]});
    let save = |r: &Value| -> Result<()> {
        fs::write(root.join("report.json"), serde_json::to_vec_pretty(r)?)?;
        Ok(())
    };
    save(&report)?;
    for m in c.models.iter().filter(|m| {
        !m.anis()
            && (all || m.id == "translate-gemma4-sub-e2b-q4-k-xl" || m.id == "plamo-3-translate-2b")
    }) {
        let p = port()?;
        let l = Launch {
            m: m.clone(),
            opt: Options::default(),
            runtime: c.runtime.clone(),
            port: p,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let worker = Task {
            tx,
            cancel: cancel.clone(),
        };
        let dirs = paths.clone();
        let start = Instant::now();
        let h = thread::spawn(move || l.run(&dirs, &worker));
        let result = (|| -> Result<Value> {
            loop {
                match rx.recv_timeout(Duration::from_secs(210)) {
                    Ok(Event::Ready(_)) => break,
                    Ok(Event::Progress(s)) => {
                        fs::write(root.join("status.txt"), format!("{}: {s}", m.id))?
                    }
                    _ => bail!("모델 시작 실패"),
                }
            }
            let startup = start.elapsed().as_millis();
            let agent = gateway::agent(90);
            let url = format!("http://127.0.0.1:{p}/v1");
            let models: Value = agent
                .get(format!("{url}/models"))
                .call()?
                .body_mut()
                .read_json()?;
            ensure!(
                models["data"]
                    .as_array()
                    .context("models")?
                    .iter()
                    .any(|v| v["id"] == m.api_model_id),
                "모델 ID가 다릅니다."
            );
            let prompt = if m.plamo() {
                "Source language: English\nTarget language: Korean\n<source_text>\nThe train leaves at seven.\n</source_text>"
            } else {
                "Translate into Korean, output only the translation. The train leaves at seven."
            };
            let mut req = json!({"model":m.api_model_id,"messages":[{"role":"user","content":prompt}],"max_tokens":48,"stream":false});
            let endpoint = format!("{url}/chat/completions");
            let response: Value = agent
                .post(&endpoint)
                .send_json(&req)?
                .body_mut()
                .read_json()?;
            let text = response["choices"][0]["message"]["content"]
                .as_str()
                .context("응답 누락")?;
            ensure!(
                !text.trim().is_empty()
                    && (!(m.plamo() || m.id.starts_with("hy-mt3-"))
                        || text.chars().any(|c| ('가'..='힣').contains(&c))),
                "잘못된 답변"
            );
            req["stream"] = true.into();
            let mut s = String::new();
            agent
                .post(&endpoint)
                .send_json(req)?
                .body_mut()
                .as_reader()
                .read_to_string(&mut s)?;
            ensure!(s.contains("data:") && s.contains("[DONE]"), "스트리밍 오류");
            Ok(json!({"id":m.id,"startup_ms":startup,"response":text,"stream":true}))
        })();
        cancel.store(true, Ordering::Relaxed);
        h.join().map_err(|_| anyhow::anyhow!("worker failed"))??;
        let output = result?;
        thread::sleep(Duration::from_millis(600));
        let _released = TcpListener::bind(("127.0.0.1", p)).context("포트 반환 실패")?;
        report["runs"]
            .as_array_mut()
            .context("report")?
            .push(output);
        save(&report)?;
    }
    Ok(())
}
