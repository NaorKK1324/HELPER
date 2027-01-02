use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedStep {
    pub tool: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Clone)]
pub enum AgentDecision {
    /// Ambient speech. No assistant message, action, or history entry.
    #[cfg(target_os = "linux")]
    Ignore,
    Steps {
        thought: Option<String>,
        steps: Vec<PlannedStep>,
    },
    Done {
        thought: Option<String>,
        summary: String,
        /// It only confirms something the user can already see.
        quiet: bool,
    },
}

/// Robustly extracts a JSON decision object from raw model output (handles fences, prose, and trailing braces).
pub fn extract_decision(raw: &str) -> Result<AgentDecision> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("empty model response"));
    }

    // 0. A plan followed by a done in the same reply: run the plan.
    if let Some(plan) = plan_before_done(trimmed) {
        return Ok(plan);
    }

    // 1. Direct JSON parse (unfenced, with lenient repair fallback for small models)
    let unfenced = strip_outer_fence(trimmed);
    if let Some(val) = parse_json_lenient(unfenced) {
        if let Some(dec) = parse_decision_value(&val) {
            return Ok(dec);
        }
    }

    // 1b. Strict Dive 2 JSONL multi-record stream (one JSON object per line with `op`/`tool`/`done`/`thought`)
    if unfenced.contains('\n') {
        if let Some(dec) = parse_jsonl_decision(unfenced) {
            return Ok(dec);
        }
    }

    // 2. Scan fenced code blocks from the end
    let mut fence_candidates = Vec::new();
    let mut rest = trimmed;
    while let Some(start) = rest.find("```") {
        let after = &rest[start + 3..];
        let body_start = after.find('\n').map(|i| i + 1).unwrap_or(0);
        let body = &after[body_start..];
        if let Some(end) = body.find("```") {
            fence_candidates.push(body[..end].trim());
            rest = &body[end + 3..];
        } else {
            break;
        }
    }
    for cand in fence_candidates.into_iter().rev() {
        if let Some(val) = parse_json_lenient(cand) {
            if let Some(dec) = parse_decision_value(&val) {
                return Ok(dec);
            }
        }
    }

    // 3. Balanced brace scan from the end (handles prose before/after JSON).
    // Skip placeholder `{"done":"..."}` stubs when scanning mixed prose+JSON so a real
    // `{"steps":[...]}` or `{"tool":"..."}` earlier in the output isn't shadowed!
    let mut fallback_placeholder: Option<AgentDecision> = None;
    let bytes = trimmed.as_bytes();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut end_idx: Option<usize> = None;

    for i in (0..bytes.len()).rev() {
        let b = bytes[i];
        if b == b'"' {
            // Count preceding backslashes
            let mut bs = 0usize;
            let mut k = i;
            while k > 0 && bytes[k - 1] == b'\\' {
                bs += 1;
                k -= 1;
            }
            if bs % 2 == 0 {
                in_string = !in_string;
            }
            continue;
        }
        if in_string {
            continue;
        }
        if b == b'}' {
            if depth == 0 {
                end_idx = Some(i);
            }
            depth += 1;
        } else if b == b'{' {
            depth -= 1;
            if depth == 0 {
                if let Some(end) = end_idx {
                    let slice = &trimmed[i..=end];
                    if let Some(val) = parse_json_lenient(slice) {
                        if let Some(dec) = parse_decision_value(&val) {
                            if is_placeholder_decision(&dec) {
                                fallback_placeholder.get_or_insert(dec);
                            } else {
                                return Ok(dec);
                            }
                        }
                    }
                    end_idx = None;
                }
            }
        }
    }

    // 4. Forward balanced-brace scan (recovers valid JSON when a model emits stray trailing `]}` or `}`!)
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let mut fdepth = 0i32;
            let mut fstr = false;
            let mut fesc = false;
            for j in i..bytes.len() {
                let b = bytes[j];
                if fesc {
                    fesc = false;
                    continue;
                }
                if fstr {
                    if b == b'\\' {
                        fesc = true;
                    } else if b == b'"' {
                        fstr = false;
                    }
                    continue;
                }
                match b {
                    b'"' => fstr = true,
                    b'{' => fdepth += 1,
                    b'}' => {
                        fdepth -= 1;
                        if fdepth == 0 {
                            let slice = &trimmed[i..=j];
                            if let Some(val) = parse_json_lenient(slice) {
                                if let Some(dec) = parse_decision_value(&val) {
                                    if is_placeholder_decision(&dec) {
                                        fallback_placeholder.get_or_insert(dec);
                                    } else {
                                        return Ok(dec);
                                    }
                                }
                            }
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        i += 1;
    }

    if let Some(ph) = fallback_placeholder {
        return Ok(ph);
    }

    Err(anyhow!(
        "could not parse JSON decision from model output: {}",
        &trimmed.chars().take(240).collect::<String>()
    ))
}

/// Some models send a plan and then a `{"done"}` in the same reply (seen with
/// gpt-6-luna, which drew nothing that way). The done cannot be true before the plan
/// has run, so the plan wins and the model confirms the result on its next turn.
fn plan_before_done(text: &str) -> Option<AgentDecision> {
    // Small models can leave trailing commas or curly quotes in the plan itself.
    scan_for_plan(text).or_else(|| json_repairs(text).find_map(|fixed| scan_for_plan(&fixed)))
}

fn scan_for_plan(text: &str) -> Option<AgentDecision> {
    let mut batch = None;
    // Steps recovered one by one from a batch with a stray brace.
    let mut loose = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        rest = &rest[start..];
        let mut objects = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
        let Some(Ok(value)) = objects.next() else {
            rest = &rest[1..];
            continue;
        };
        rest = &rest[objects.byte_offset()..];
        let is_done = value.get("done").is_some() || value.get("tool").and_then(Value::as_str) == Some("done");
        let is_batch = value.get("steps").or_else(|| value.get("actions")).is_some_and(Value::is_array);
        match parse_decision_value(&value) {
            Some(AgentDecision::Steps { thought, steps }) if is_batch && !steps.is_empty() => {
                batch = Some(AgentDecision::Steps { thought, steps });
            }
            Some(AgentDecision::Steps { steps, .. }) => loose.extend(steps),
            _ if is_done && batch.is_some() => return batch,
            _ if is_done && !loose.is_empty() && text.contains("\"steps\"") => {
                return Some(AgentDecision::Steps { thought: None, steps: loose });
            }
            _ => {}
        }
    }
    None
}

fn is_placeholder_decision(dec: &AgentDecision) -> bool {
    match dec {
        #[cfg(target_os = "linux")]
        AgentDecision::Ignore => false,
        AgentDecision::Done { summary, .. } => matches!(summary.trim(), "" | "." | ".." | "..." | "…" | "<verified summary>"),
        AgentDecision::Steps { steps, .. } => steps.is_empty(),
    }
}

fn strip_outer_fence(s: &str) -> &str {
    let t = s.trim();
    if let Some(after) = t.strip_prefix("```") {
        let after = after
            .strip_prefix("json")
            .or_else(|| after.strip_prefix("JSON"))
            .unwrap_or(after);
        let after = after.trim_start_matches(['\r', '\n', ' ']);
        if let Some(inner) = after.strip_suffix("```") {
            return inner.trim();
        }
    }
    t
}

/// Tries strict JSON first, then repairs common small-model syntax slips.
fn parse_json_lenient(s: &str) -> Option<Value> {
    serde_json::from_str(s)
        .ok()
        .or_else(|| json_repairs(s).find_map(|fixed| serde_json::from_str(&fixed).ok()))
}

/// Repaired copies of `s`, gentlest first: without trailing commas, then also with curly
/// quotes straightened. That order keeps curly quotes inside an otherwise valid string.
fn json_repairs(s: &str) -> impl Iterator<Item = String> {
    let commas = Some(strip_trailing_commas(s)).filter(|fixed| fixed != s);
    let quotes = s
        .contains(['\u{201C}', '\u{201D}'])
        .then(|| strip_trailing_commas(&s.replace(['\u{201C}', '\u{201D}'], "\"")));
    commas.into_iter().chain(quotes)
}

/// Removes commas before `}` or `]` without touching string contents.
fn strip_trailing_commas(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut in_str = false;
    let mut esc = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            out.push(b);
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push(b);
            i += 1;
            continue;
        }
        if b == b',' {
            let mut j = i + 1;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b'}' | b']') {
                i += 1;
                continue;
            }
        }
        out.push(b);
        i += 1;
    }
    // Only ASCII commas were removed, so this is still valid UTF-8.
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn is_quiet(value: &Value) -> bool {
    value.get("quiet").and_then(|v| v.as_bool()) == Some(true)
}

fn parse_decision_value(val: &Value) -> Option<AgentDecision> {
    let obj = val.as_object()?;
    #[cfg(target_os = "linux")]
    if obj.len() == 1 && obj.get("ignore").and_then(Value::as_bool) == Some(true) {
        return Some(AgentDecision::Ignore);
    }
    let thought = obj
        .get("thought")
        .or_else(|| obj.get("plan"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let quiet = is_quiet(val) || obj.get("args").is_some_and(is_quiet);

    // Batch multi-action steps: {"steps": [{"tool": "...", "args": {...}}, ...]}
    if let Some(arr) = obj.get("steps").or_else(|| obj.get("actions")).and_then(|v| v.as_array()) {
        let mut steps = Vec::new();
        for item in arr {
            if let Some(sobj) = item.as_object() {
                // Small models also name the tool `action` or `name`.
                let named = ["tool", "action", "name"]
                    .into_iter()
                    .find_map(|key| Some((key, sobj.get(key)?.as_str()?)));
                if let Some((tool_key, tool)) = named {
                    let mut args = step_args(sobj, tool_key);
                    // The flag may sit beside the steps or the args instead of inside the args.
                    if tool.trim() == "done" && (quiet || is_quiet(item)) {
                        if let Some(args) = args.as_object_mut() {
                            args.insert("quiet".into(), Value::Bool(true));
                        }
                    }
                    steps.push(PlannedStep {
                        tool: tool.trim().to_string(),
                        args,
                    });
                }
            }
        }
        if !steps.is_empty() {
            if steps.len() == 1 && steps[0].tool == "done" {
                let summary = steps[0]
                    .args
                    .get("summary")
                    .or_else(|| steps[0].args.get("text"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Done")
                    .to_string();
                return Some(AgentDecision::Done { thought, summary, quiet: is_quiet(&steps[0].args) });
            }
            return Some(AgentDecision::Steps { thought, steps });
        }
    }

    // Single tool call: {"tool": "...", "args": {...}} or Dive 2 {"seq": 1, "op": "...", "args": {...}}
    if let Some(tool) = obj
        .get("tool")
        .or_else(|| obj.get("op"))
        .and_then(|v| v.as_str())
    {
        let tool = tool.trim();
        if tool == "done" || tool == "finish" {
            let summary = obj
                .get("args")
                .and_then(|a| a.get("summary").or_else(|| a.get("text")).or_else(|| a.get("message")))
                .or_else(|| obj.get("summary"))
                .or_else(|| obj.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("Task completed.")
                .to_string();
            return Some(AgentDecision::Done { thought, summary, quiet });
        }
        let args = step_args(obj, "tool");
        return Some(AgentDecision::Steps {
            thought,
            steps: vec![PlannedStep {
                tool: tool.to_string(),
                args,
            }],
        });
    }

    // Direct completion: {"done": "..."} or {"text": "..."}
    if let Some(summary) = obj
        .get("done")
        .or_else(|| obj.get("text"))
        .or_else(|| obj.get("summary"))
        .and_then(|v| v.as_str())
    {
        return Some(AgentDecision::Done {
            thought,
            summary: summary.trim().to_string(),
            quiet,
        });
    }

    // An empty plan is valid: the model may hold back until a half-spoken request is clear.
    if obj.get("steps").and_then(|v| v.as_array()).is_some_and(|a| a.is_empty()) {
        return Some(AgentDecision::Steps { thought, steps: Vec::new() });
    }

    None
}

/// A step's `args` (or `arguments`), or, when the model wrote them flat beside the tool,
/// those fields without the one that named the tool.
fn step_args(step: &serde_json::Map<String, Value>, tool_key: &str) -> Value {
    step.get("args").or_else(|| step.get("arguments")).cloned().unwrap_or_else(|| {
        Value::Object(
            step.iter()
                .filter(|(key, _)| key.as_str() != tool_key)
                .filter(|(key, _)| !matches!(key.as_str(), "tool" | "op" | "seq" | "thought" | "plan"))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    })
}

fn parse_jsonl_decision(raw: &str) -> Option<AgentDecision> {
    let mut thought: Option<String> = None;
    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut saw_any_json_line = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            return None;
        };
        let Some(obj) = val.as_object() else {
            return None;
        };
        saw_any_json_line = true;
        if let Some(th) = obj
            .get("thought")
            .or_else(|| obj.get("plan"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            thought = Some(th.to_string());
        }
        if let Some(op) = obj
            .get("op")
            .or_else(|| obj.get("tool"))
            .and_then(|v| v.as_str())
        {
            let tool = op.trim().to_string();
            let args = step_args(obj, "tool");
            steps.push(PlannedStep { tool, args });
        } else if let Some(done) = obj.get("done").and_then(|v| v.as_str()) {
            steps.push(PlannedStep {
                tool: "done".into(),
                args: serde_json::json!({ "summary": done.trim(), "quiet": is_quiet(&val) }),
            });
        }
    }

    if !saw_any_json_line || steps.is_empty() {
        return None;
    }
    if steps.len() == 1 && steps[0].tool == "done" {
        let summary = steps[0]
            .args
            .get("summary")
            .or_else(|| steps[0].args.get("text"))
            .and_then(|v| v.as_str())
            .unwrap_or("Done")
            .to_string();
        return Some(AgentDecision::Done { thought, summary, quiet: is_quiet(&steps[0].args) });
    }
    Some(AgentDecision::Steps { thought, steps })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_wins_over_a_done_sent_with_it() {
        let plan = r#"{"steps":[{"tool":"click","args":{"name":"Rectangle"}},{"tool":"drag","args":{"from_x":1,"from_y":2,"to_x":3,"to_y":4}}]}"#;
        for reply in [
            format!(r#"{plan} /analysis {{"done":"Created the diagram."}}"#),
            format!(r#"{plan}{{"done":"Drew it."}}"#),
            format!("{plan}\n\u{5929}\u{5929} waswo\n\n{{\"done\":\"Added it.\"}}"),
        ] {
            let AgentDecision::Steps { steps, .. } = extract_decision(&reply).unwrap() else { panic!("{reply}") };
            assert_eq!(steps.iter().map(|s| s.tool.as_str()).collect::<Vec<_>>(), ["click", "drag"]);
        }
        // One brace too many inside the batch: the steps are still recovered.
        let broken = r#"{"steps":[{"tool":"draw_strokes","args":{"shapes":[]}}},{"tool":"screenshot","args":{}}]} ( {"done":"Made it."}"#;
        let AgentDecision::Steps { steps, .. } = extract_decision(broken).unwrap() else { panic!() };
        assert_eq!(steps[0].tool, "draw_strokes");
        let flat = r#"{"steps":[{"tool":"click","name":"Rectangle"},{"tool":"drag","from_x":1,"to_x":2}]}"#;
        let AgentDecision::Steps { steps, .. } = extract_decision(flat).unwrap() else { panic!() };
        assert_eq!(steps[0].args["name"], "Rectangle");
        assert_eq!(steps[1].args["from_x"], 1);
        // A done alone, or after prose, is still a done.
        assert!(matches!(extract_decision(r#"Looks good. {"done":"It is 42"}"#).unwrap(), AgentDecision::Done { .. }));
        assert!(matches!(extract_decision(r#"{"steps":[{"tool":"done","args":{"summary":"Ok"}}]}"#).unwrap(), AgentDecision::Done { .. }));
    }

    #[test]
    fn a_reply_can_be_marked_as_already_visible() {
        for (raw, expected) in [
            (r#"{"quiet":true,"done":"Opened GitHub"}"#, true),
            (r#"{"tool":"done","args":{"quiet":true,"summary":"Opened GitHub"}}"#, true),
            (r#"{"steps":[{"tool":"done","args":{"quiet":true,"summary":"Opened GitHub"}}]}"#, true),
            (r#"{"done":"It is 42"}"#, false),
            (r#"{"quiet":false,"done":"It is 42"}"#, false),
        ] {
            assert!(matches!(extract_decision(raw).unwrap(), AgentDecision::Done { quiet, .. } if quiet == expected), "{raw}");
        }
        let batch = r#"{"quiet":true,"steps":[{"tool":"click","args":{"id":"e1"}},{"tool":"done","args":{"summary":"Paused"}}]}"#;
        let AgentDecision::Steps { steps, .. } = extract_decision(batch).unwrap() else { panic!() };
        assert_eq!(steps[1].args["quiet"], true);
        assert!(steps[0].args.get("quiet").is_none());
    }

    #[test]
    fn parses_single_batch_and_fenced_decisions() {
        let d1 = extract_decision(r#"{"tool":"open_url","args":{"url":"https://youtube.com"}}"#).unwrap();
        match d1 {
            AgentDecision::Steps { steps, .. } => {
                assert_eq!(steps.len(), 1);
                assert_eq!(steps[0].tool, "open_url");
            }
            _ => panic!("expected steps"),
        }

        let d2 = extract_decision(
            "Sure! Here is the next action:\n```json\n{\"thought\":\"open calc\",\"steps\":[{\"tool\":\"open_app\",\"args\":{\"app\":\"calc\"}}]}\n```",
        )
        .unwrap();
        match d2 {
            AgentDecision::Steps { thought, steps } => {
                assert_eq!(thought.as_deref(), Some("open calc"));
                assert_eq!(steps[0].tool, "open_app");
            }
            _ => panic!("expected steps"),
        }

        let d3 = extract_decision(r#"{"tool":"done","args":{"summary":"Computed 42"}}"#).unwrap();
        match d3 {
            AgentDecision::Done { summary, .. } => assert_eq!(summary, "Computed 42"),
            _ => panic!("expected done"),
        }

        // Recovers full batch even when a model appends stray trailing `]}`!
        let d4 = extract_decision(
            r#"{"steps":[{"tool":"click","args":{"name":"Pencil"}},{"tool":"click","args":{"x":1955,"y":376}}]}]}"#,
        )
        .unwrap();
        match d4 {
            AgentDecision::Steps { steps, .. } => assert_eq!(steps.len(), 2),
            _ => panic!("expected steps"),
        }

        // Parses strict Dive 2 multi-line JSONL records cleanly in sequence order
        let d5 = extract_decision(
            "{\"thought\":\"Listing apps\"}\n{\"seq\":1,\"op\":\"list_apps\",\"args\":{\"query\":\"calc\"}}\n{\"seq\":2,\"op\":\"done\",\"args\":{\"summary\":\"Listed\"}}\n",
        )
        .unwrap();
        match d5 {
            AgentDecision::Steps { thought, steps } => {
                assert_eq!(thought.as_deref(), Some("Listing apps"));
                assert_eq!(steps.len(), 2);
                assert_eq!(steps[0].tool, "list_apps");
                assert_eq!(steps[1].tool, "done");
            }
            _ => panic!("expected steps"),
        }
    }

    #[test]
    fn empty_plan_is_valid_but_never_hides_a_real_one() {
        let waiting = r#"{"thought":"Waiting to hear which file you mean.","steps":[]}"#;
        assert!(matches!(extract_decision(waiting), Ok(AgentDecision::Steps { steps, .. }) if steps.is_empty()));
        let mixed = format!(r#"{{"tool":"inspect","args":{{}}}} {waiting}"#);
        assert!(matches!(extract_decision(&mixed), Ok(AgentDecision::Steps { steps, .. }) if steps.len() == 1));
        assert!(matches!(extract_decision(r#"{"steps":[],"done":"Hi"}"#), Ok(AgentDecision::Done { .. })));
        assert!(extract_decision(r#"{"steps":[{"args":{}}]}"#).is_err());
    }

    #[test]
    fn repairs_small_model_trailing_commas_smart_quotes_and_aliases() {
        let trailing = r#"{"steps":[{"tool":"click","args":{"id":"e5",},},],}"#;
        assert!(matches!(extract_decision(trailing), Ok(AgentDecision::Steps { steps, .. }) if steps.len() == 1 && steps[0].tool == "click"));

        let smart = "{\u{201C}steps\u{201D}:[{\u{201C}action\u{201D}:\u{201C}type_text\u{201D},\u{201C}arguments\u{201D}:{\u{201C}text\u{201D}:\u{201C}hello, world\u{201D}}}]}";
        match extract_decision(smart).unwrap() {
            AgentDecision::Steps { steps, .. } => {
                assert_eq!(steps.len(), 1);
                assert_eq!(steps[0].tool, "type_text");
                assert_eq!(steps[0].args["text"], "hello, world");
            }
            other => panic!("expected Steps, got {other:?}"),
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn ignored_speech_has_no_reply_payload() {
    assert!(matches!(extract_decision(r#"{"ignore":true}"#), Ok(AgentDecision::Ignore)));
    assert!(extract_decision(r#"{"ignore":false}"#).is_err());
}
