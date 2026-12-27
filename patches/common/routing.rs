//! Passive metadata only. No raw headers, prompts, response text or credentials.
use serde::{Deserialize, Serialize};
use std::{
    collections::{VecDeque, hash_map::DefaultHasher},
    env, fs,
    hash::{Hash, Hasher},
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
const MAX: usize = 12;
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn hash(value: &str) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

// Accept versioned slugs and date suffixes, never arbitrary header strings.
fn label(value: &str) -> String {
    let v = value.trim().to_ascii_lowercase();
    if v.is_empty() {
        return "empty".into();
    }
    if matches!(v.as_str(), "astra" | "luna" | "gpt-reserve") {
        return v;
    }
    let mut parts = v.split('-');
    if parts.next() != Some("gpt") {
        return "?".into();
    }
    let version = parts.next().unwrap_or_default();
    if version.len() > 10
        || !version
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return "?".into();
    }
    let family = parts.next().unwrap_or_default();
    if !matches!(family, "astra" | "luna" | "sol" | "terra") {
        return "?".into();
    }
    let suffix = parts.collect::<Vec<_>>().join("-");
    if !suffix.is_empty()
        && suffix != "latest"
        && !(suffix.len() == 10
            && suffix.split('-').map(str::len).eq([4, 2, 2])
            && suffix.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
    {
        return "?".into();
    }
    v
}
fn has(name: &str, family: &str) -> bool {
    label(name).split('-').any(|p| p == family)
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Sample {
    enabled: String,
    faster: String,
    model: String,
    payload: String,
    phase: String,
    first_ms: Option<u64>,
    tokens: Option<u64>,
    duration_ms: u64,
    reused: Option<bool>,
}
fn show(s: &str) -> &str {
    if s.is_empty() { "-" } else { s }
}
impl Sample {
    pub(crate) fn headers(&mut self, headers: &http::HeaderMap, phase: &str) {
        // A payload label alone cannot tell us whether the server sent headers.
        if self.phase.is_empty()
            && !headers.is_empty()
            && matches!(
                phase,
                "codex.response.metadata" | "response.metadata" | "HTTP" | "HTTP101"
            )
        {
            self.phase = phase.into();
        }
        let enabled = headers.get("x-codex-safety-buffering-enabled");
        let faster = headers.get("x-codex-safety-buffering-faster-model");
        if let Some(v) = enabled {
            self.enabled = match v.to_str().unwrap_or("?").to_ascii_lowercase().as_str() {
                "true" => "true",
                "false" => "false",
                "" => "empty",
                _ => "?",
            }
            .into()
        }
        if let Some(v) = faster {
            self.faster = label(v.to_str().unwrap_or("?"))
        }
        if enabled.is_some() || faster.is_some() {
            self.phase = phase.into()
        }
        if let Some(v) = headers
            .get("openai-model")
            .or_else(|| headers.get("x-openai-model"))
        {
            self.model = label(v.to_str().unwrap_or("?"));
            if self.phase.is_empty() {
                self.phase = phase.into()
            }
        }
    }
    fn full(&self) -> bool {
        self.enabled == "true" && !matches!(self.faster.as_str(), "" | "empty" | "?")
    }
    fn missing(&self) -> bool {
        self.enabled.is_empty()
            && self.faster.is_empty()
            && (has(&self.model, "astra")
                || (self.model.is_empty()
                    && matches!(
                        self.phase.as_str(),
                        "codex.response.metadata" | "response.metadata"
                    )
                    && has(&self.payload, "astra")))
    }
}

pub(crate) struct Observation {
    pub(crate) sample: Sample,
    start: Instant,
    thread: Option<String>,
    model: String,
    src: String,
}
impl Observation {
    pub(crate) fn new(thread: Option<&str>, model: &str, src: &str, reused: Option<bool>) -> Self {
        Self {
            start: Instant::now(),
            sample: Sample {
                reused,
                ..Default::default()
            },
            thread: thread.map(str::to_string),
            model: label(model),
            src: src.into(),
        }
    }
    pub(crate) fn event(
        &mut self,
        kind: &str,
        model: Option<&str>,
        response: Option<&serde_json::Value>,
    ) {
        if let Some(v) = model {
            self.sample.model = label(v)
        }
        if kind == "response.output_text.delta" && self.sample.first_ms.is_none() {
            self.sample.first_ms = Some(self.start.elapsed().as_millis() as u64)
        }
        if let Some(r) = response {
            if let Some(v) = r.get("model").and_then(|v| v.as_str()) {
                self.sample.payload = label(v)
            }
            if let Some(n) = r.pointer("/usage/output_tokens").and_then(|v| v.as_u64()) {
                self.sample.tokens = Some(n)
            }
        }
    }
    pub(crate) fn finish(&mut self) {
        self.sample.duration_ms = self.start.elapsed().as_millis() as u64;
        if let Some(thread) = self.thread.take() {
            record(&thread, &self.model, &self.src, &self.sample)
        }
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
struct State {
    transport: String,
    good: u32,
    absent: u32,
    since: Option<u64>,
    count: u64,
    paired: u64,
    history: VecDeque<(u64, String, Sample)>,
}
impl State {
    fn push(&mut self, src: &str, x: &Sample) {
        if src != "Upgrade" {
            if self.transport != src {
                self.transport = src.into();
                self.good = 0;
                self.absent = 0;
                self.paired = 0;
                self.count = 0;
                self.since = None;
            }
            self.count = self.count.saturating_add(1);
            if x.full() {
                self.good = self.good.saturating_add(1);
                self.absent = 0;
                self.paired = self.paired.saturating_add(1);
            } else if x.missing() && self.good >= 2 {
                self.absent = self.absent.saturating_add(1)
            } else {
                self.absent = 0;
                self.good = 0
            }
            if has(&x.model, "luna")
                || (x.model.is_empty() && has(&x.payload, "luna"))
                || self.absent >= 2
            {
                self.since.get_or_insert_with(now);
            } else {
                self.since = None;
            }
        }
        while self.history.len() >= MAX {
            self.history.pop_front();
        }
        self.history.push_back((now(), src.into(), x.clone()));
    }
}
fn directory() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(env::var_os("LOCALAPPDATA")?)
    } else {
        PathBuf::from(env::var_os("HOME")?).join("Library/Caches")
    };
    if !base.is_absolute() {
        return None;
    }
    let scope = hash(&env::var("CODEX_HOME").unwrap_or_default());
    Some(base.join("codex-fast").join(format!(
        "routing-v2-{}-{scope:x}",
        env!("CARGO_PKG_VERSION")
    )))
}
fn path(id: &str, model: &str) -> Option<PathBuf> {
    if id.is_empty() || id.len() > 128 || !has(model, "astra") {
        return None;
    }
    Some(directory()?.join(format!("{:x}-{:x}.json", hash(&label(model)), hash(id))))
}
fn read(p: &std::path::Path) -> Option<State> {
    let meta = fs::symlink_metadata(p).ok()?;
    if !meta.is_file()
        || meta.len() > 16384
        || meta.modified().ok()?.elapsed().ok()?.as_secs() > 86400
    {
        return None;
    }
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}
static LOCK: Mutex<()> = Mutex::new(());
fn record(id: &str, model: &str, src: &str, x: &Sample) {
    let Some(p) = path(id, model) else { return };
    let Some(parent) = p.parent() else { return };
    let Ok(_lock) = LOCK.lock() else { return };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let mut state = read(&p).unwrap_or_default();
    state.push(src, x);
    let Ok(data) = serde_json::to_vec(&state) else {
        return;
    };
    let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
    let Ok(mut f) = fs::File::create_new(&tmp) else {
        return;
    };
    let ok = f.write_all(&data).is_ok();
    drop(f);
    if !ok || fs::rename(&tmp, &p).is_err() {
        let _ = fs::remove_file(tmp);
    }
}
pub fn suspected(id: &str, model: &str) -> bool {
    path(id, model)
        .and_then(|p| read(&p))
        .is_some_and(|s| s.since.is_some())
}
pub fn report(id: &str, model: &str) -> String {
    let Some(p) = path(id, model) else {
        return "Routing: no active Astra thread".into();
    };
    let Some(state) = read(&p) else {
        return "Routing: no local data. Stock or remote daemon? Try --no-daemon.".into();
    };
    let mut out = format!(
        "Routing {} • {} responses • {} paired • {}. Unconfirmed metadata only.\n",
        label(model),
        state.count,
        state.paired,
        state.since.map_or("no warning".to_owned(), |t| format!(
            "🔴 Luna suspected {}s",
            now().saturating_sub(t)
        ))
    );
    let mut prior = (0u64, 0u64);
    if let Some(entries) = p.parent().and_then(|d| fs::read_dir(d).ok()) {
        let prefix = format!("{:x}-", hash(&label(model)));
        for e in entries.flatten().take(256) {
            if e.path() != p
                && e.file_name().to_string_lossy().starts_with(&prefix)
                && e.path().extension().is_some_and(|x| x == "json")
                && let Some(s) = read(&e.path())
                && s.transport == state.transport
            {
                prior.0 = prior.0.saturating_add(s.paired);
                prior.1 = prior.1.saturating_add(s.count);
            }
        }
    }
    out += &format!(
        "Other recent threads (same client/model/transport): {}/{} paired, informational only.\n",
        prior.0, prior.1
    );
    out += "UTC • enabled/faster • header / response.model • first text ms / output tokens per elapsed second. - missing, ? unknown\n";
    for (time, src, x) in &state.history {
        let rate = match x.tokens {
            Some(n) if x.duration_ms > 0 => {
                format!("{:.1}", n as f64 * 1000. / x.duration_ms as f64)
            }
            _ => "-".into(),
        };
        let reused = match x.reused {
            Some(true) => "+",
            Some(false) => " new",
            None => "",
        };
        out += &format!(
            "{:02}:{:02}:{:02} {src}{reused} {} {}/{} {}/{} {}/{}\n",
            time / 3600 % 24,
            time / 60 % 60,
            time % 60,
            show(&x.phase),
            show(&x.enabled),
            show(&x.faster),
            show(&x.model),
            show(&x.payload),
            x.first_ms.map_or("-".into(), |n| n.to_string()),
            rate
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        for name in [
            "gpt-6-astra",
            "gpt-6.2-astra",
            "GPT-6.3-Astra",
            "gpt-7-astra-2026-03-10",
        ] {
            assert!(has(name, "astra"))
        }
        for name in ["gpt-5.6-luna", "gpt-6-luna", "luna"] {
            assert!(has(name, "luna"))
        }
        for name in [
            "private-luna",
            "gpt-reserve",
            "gpt-6.3-astra",
            "gpt-6-luna-invalid",
        ] {
            assert!(!has(name, "luna"))
        }
    }
    #[test]
    fn reused_socket_with_payload_label_only() {
        let mut sample = Sample {
            payload: "gpt-6.3-astra".into(),
            reused: Some(true),
            ..Default::default()
        };
        let mut headers = http::HeaderMap::new();
        headers.insert("x-codex-safety-buffering-enabled", "true".parse().unwrap());
        headers.insert(
            "x-codex-safety-buffering-faster-model",
            "gpt-6-luna".parse().unwrap(),
        );
        sample.headers(&headers, "codex.response.metadata");
        let mut state = State::default();
        for _ in 0..3 {
            state.push("WS", &sample);
            assert!(state.since.is_none());
        }
        let mut unknown = sample.clone();
        unknown.enabled.clear();
        unknown.faster.clear();
        unknown.phase.clear();
        assert!(!unknown.missing());
        let mut missing = unknown.clone();
        let mut other = http::HeaderMap::new();
        other.insert("content-type", "application/json".parse().unwrap());
        missing.headers(&other, "codex.response.metadata");
        state.push("WS", &missing);
        assert!(state.since.is_none());
        state.push("WS", &missing);
        assert!(state.since.is_some());
        state.push("WS", &unknown);
        assert!(state.since.is_none());
        unknown.payload = "gpt-6-luna".into();
        state.push("WS", &unknown);
        assert!(state.since.is_some());
    }
    #[test]
    fn transitions() {
        let mut state = State::default();
        let bare = Sample {
            model: "gpt-6.3-astra".into(),
            ..Default::default()
        };
        let mut full = bare.clone();
        let mut h = http::HeaderMap::new();
        h.insert(
            "X-Codex-Safety-Buffering-Enabled",
            http::HeaderValue::from_static("true"),
        );
        h.insert(
            "x-codex-safety-buffering-faster-model",
            http::HeaderValue::from_static("gpt-6-luna"),
        );
        full.headers(&h, "HTTP");
        assert!(full.full());
        for v in [&bare, &bare, &full, &full, &bare] {
            state.push("WS", v);
            assert!(state.since.is_none())
        }
        state.push("Upgrade", &bare);
        state.push("WS", &bare);
        assert!(state.since.is_some());
        for v in [&full, &full, &bare, &Sample::default(), &bare, &full, &full] {
            state.push("WS", v);
            assert!(state.since.is_none())
        }
        for _ in 0..3 {
            state.push("SSE", &bare);
            assert!(state.since.is_none())
        }
        assert_eq!(state.history.len(), MAX);
        state.push(
            "WS",
            &Sample {
                model: "gpt-6-luna".into(),
                ..Default::default()
            },
        );
        assert!(state.since.is_some());
        h.insert(
            "x-codex-safety-buffering-faster-model",
            http::HeaderValue::from_static("private-value"),
        );
        h.insert(
            "x-codex-safety-buffering-enabled",
            http::HeaderValue::from_static("false"),
        );
        full.headers(&h, "HTTP");
        assert!(!full.full() && !full.missing());
        assert_eq!(&full.faster, "?");
        assert_eq!(&full.enabled, "false");
        assert!(
            !serde_json::to_string(&full)
                .unwrap()
                .contains("private-value")
        );
    }
}
