//! Zero-cost streaming parser that converts `<think>...</think>` tags and
//! `reasoning_content` deltas into collapsible Claude/Antigravity-style steps.

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThinkingStep {
    pub index: usize,
    pub kind: &'static str, // "thinking" | "tool"
    pub title: String,
    pub raw: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThinkEvent {
    StepStarted { index: usize, kind: &'static str, title: String },
    StepTitle { index: usize, title: String },
    ThinkingDelta { index: usize, delta: String },
    StepCompleted { index: usize },
    ContentDelta { delta: String },
}

const OPEN_TAG: &str = "<think>";
const CLOSE_TAG: &str = "</think>";

/// Streaming parser that splits inline `<think>...</think>` blocks and
/// `reasoning_content` chunks without buffering the entire response.
pub struct ThinkingParser {
    in_think: bool,
    tag_buf: String,
    current_line: String,
    current_step: Option<usize>,
    next_index: usize,
    in_fence: bool,
    pub steps: Vec<ThinkingStep>,
}

impl Default for ThinkingParser {
    fn default() -> Self {
        Self::new()
    }
}

impl ThinkingParser {
    pub fn new() -> Self {
        Self {
            in_think: false,
            tag_buf: String::new(),
            current_line: String::new(),
            current_step: None,
            next_index: 0,
            in_fence: false,
            steps: Vec::new(),
        }
    }

    /// Feed a `reasoning_content` delta (always inside thinking).
    pub fn push_reasoning(&mut self, chunk: &str) -> Vec<ThinkEvent> {
        let mut out = Vec::new();
        if !chunk.is_empty() {
            self.append_thinking(chunk, &mut out);
        }
        out
    }

    /// Feed a normal `content` delta that may contain `<think>...</think>` tags.
    pub fn push_content(&mut self, chunk: &str) -> Vec<ThinkEvent> {
        let mut out = Vec::new();
        if chunk.is_empty() {
            return out;
        }
        self.tag_buf.push_str(chunk);

        loop {
            if self.in_think {
                if let Some(pos) = self.tag_buf.find(CLOSE_TAG) {
                    let before = self.tag_buf[..pos].to_string();
                    if !before.is_empty() {
                        self.append_thinking(&before, &mut out);
                    }
                    self.tag_buf.drain(..pos + CLOSE_TAG.len());
                    self.close_current_step(&mut out);
                    self.in_think = false;
                } else {
                    let keep = partial_suffix_len(&self.tag_buf, CLOSE_TAG);
                    let emit_len = self.tag_buf.len() - keep;
                    if emit_len > 0 {
                        let part = self.tag_buf[..emit_len].to_string();
                        self.tag_buf.drain(..emit_len);
                        self.append_thinking(&part, &mut out);
                    }
                    break;
                }
            } else {
                // Track fenced code blocks outside thinking so literal `<think>` in code is untouched.
                if let Some(pos) = self.tag_buf.find(OPEN_TAG) {
                    let before = &self.tag_buf[..pos];
                    let fences = before.matches("```").count();
                    let will_be_in_fence = if fences % 2 == 1 { !self.in_fence } else { self.in_fence };
                    if will_be_in_fence {
                        let emit_end = pos + OPEN_TAG.len();
                        let part = self.tag_buf[..emit_end].to_string();
                        self.in_fence = will_be_in_fence;
                        self.tag_buf.drain(..emit_end);
                        out.push(ThinkEvent::ContentDelta { delta: part });
                    } else {
                        let part = self.tag_buf[..pos].to_string();
                        self.in_fence = will_be_in_fence;
                        if !part.is_empty() {
                            out.push(ThinkEvent::ContentDelta { delta: part });
                        }
                        self.tag_buf.drain(..pos + OPEN_TAG.len());
                        self.in_think = true;
                        self.ensure_step("Analyzing request", &mut out);
                    }
                } else {
                    let keep = partial_suffix_len(&self.tag_buf, OPEN_TAG);
                    let emit_len = self.tag_buf.len() - keep;
                    if emit_len > 0 {
                        let part = self.tag_buf[..emit_len].to_string();
                        if part.matches("```").count() % 2 == 1 {
                            self.in_fence = !self.in_fence;
                        }
                        self.tag_buf.drain(..emit_len);
                        out.push(ThinkEvent::ContentDelta { delta: part });
                    }
                    break;
                }
            }
        }
        out
    }

    /// Close any open reasoning step (call before dispatching a tool).
    pub fn break_for_tool(&mut self, tool_title: String) -> Vec<ThinkEvent> {
        let mut out = Vec::new();
        self.close_current_step(&mut out);
        let idx = self.next_index;
        self.next_index += 1;
        self.steps.push(ThinkingStep {
            index: idx,
            kind: "tool",
            title: tool_title.clone(),
            raw: String::new(),
            done: false,
        });
        out.push(ThinkEvent::StepStarted { index: idx, kind: "tool", title: tool_title });
        out
    }

    pub fn complete_tool_step(&mut self, index: usize, output_summary: &str) -> Option<ThinkEvent> {
        let step = self.steps.iter_mut().find(|s| s.index == index)?;
        if !output_summary.is_empty() {
            step.raw = output_summary.to_string();
        }
        step.done = true;
        Some(ThinkEvent::StepCompleted { index })
    }

    /// Flush remaining buffered characters at end of stream.
    pub fn finish(&mut self) -> Vec<ThinkEvent> {
        let mut out = Vec::new();
        if !self.tag_buf.is_empty() {
            let rem = std::mem::take(&mut self.tag_buf);
            if self.in_think {
                self.append_thinking(&rem, &mut out);
            } else {
                out.push(ThinkEvent::ContentDelta { delta: rem });
            }
        }
        self.close_current_step(&mut out);
        self.in_think = false;
        out
    }

    pub fn steps_json(&self) -> Value {
        Value::Array(
            self.steps
                .iter()
                .map(|s| json!({"index": s.index, "kind": s.kind, "title": s.title, "raw": s.raw, "done": s.done}))
                .collect(),
        )
    }

    fn ensure_step(&mut self, initial_title: &str, out: &mut Vec<ThinkEvent>) -> usize {
        if let Some(idx) = self.current_step {
            return idx;
        }
        let idx = self.next_index;
        self.next_index += 1;
        self.current_step = Some(idx);
        self.steps.push(ThinkingStep {
            index: idx,
            kind: "thinking",
            title: initial_title.to_string(),
            raw: String::new(),
            done: false,
        });
        out.push(ThinkEvent::StepStarted {
            index: idx,
            kind: "thinking",
            title: initial_title.to_string(),
        });
        idx
    }

    fn close_current_step(&mut self, out: &mut Vec<ThinkEvent>) {
        if let Some(idx) = self.current_step.take() {
            self.current_line.clear();
            if let Some(step) = self.steps.iter_mut().find(|s| s.index == idx) {
                step.done = true;
            }
            out.push(ThinkEvent::StepCompleted { index: idx });
        }
    }

    fn append_thinking(&mut self, chunk: &str, out: &mut Vec<ThinkEvent>) {
        let mut idx = self.ensure_step("Analyzing request", out);
        for ch in chunk.chars() {
            if ch == '\n' {
                let line = self.current_line.trim().to_string();
                self.current_line.clear();
                if line.is_empty() {
                    if let Some(step) = self.steps.iter().find(|s| s.index == idx) {
                        if step.raw.trim().len() > 80 {
                            self.close_current_step(out);
                            idx = self.ensure_step("Weighing approach", out);
                            continue;
                        }
                    }
                } else if let Some(title) = extract_step_title(&line) {
                    if let Some(step) = self.steps.iter_mut().find(|s| s.index == idx) {
                        if step.title != title {
                            step.title = title.clone();
                            out.push(ThinkEvent::StepTitle { index: idx, title });
                        }
                    }
                }
            } else {
                self.current_line.push(ch);
            }
            if let Some(step) = self.steps.iter_mut().find(|s| s.index == idx) {
                step.raw.push(ch);
            }
        }
        out.push(ThinkEvent::ThinkingDelta { index: idx, delta: chunk.to_string() });
    }
}

fn partial_suffix_len(s: &str, tag: &str) -> usize {
    let max = (tag.len() - 1).min(s.len());
    for len in (1..=max).rev() {
        if s.ends_with(&tag[..len]) {
            return len;
        }
    }
    0
}

fn extract_step_title(line: &str) -> Option<String> {
    let trimmed = line
        .trim_start_matches(['#', '-', '*', ' '])
        .trim_matches(['*', ':', '.'])
        .trim();
    if trimmed.len() < 6 || trimmed.len() > 72 {
        return None;
    }
    const VERBS: &[&str] = &[
        "Analyzing", "Checking", "Comparing", "Designing", "Editing", "Estimating",
        "Exploring", "Fixing", "Inspecting", "Looking", "Planning", "Reading",
        "Reviewing", "Searching", "Testing", "Tracing", "Updating", "Verifying",
        "Weighing", "Writing",
    ];
    let first = trimmed.split_whitespace().next()?;
    let is_heading = line.trim_start().starts_with('#') || line.trim_start().starts_with("**");
    if is_heading || VERBS.iter().any(|v| v.eq_ignore_ascii_case(first)) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_split_think_tags_and_titles() {
        let mut p = ThinkingParser::new();
        let mut ev = Vec::new();
        ev.extend(p.push_content("Hi <thi"));
        ev.extend(p.push_content("nk>Checking workspace layout\nLet's inspect files."));
        ev.extend(p.push_content("</thi"));
        ev.extend(p.push_content("nk>Done!"));
        ev.extend(p.finish());

        let content: String = ev
            .iter()
            .filter_map(|e| match e {
                ThinkEvent::ContentDelta { delta } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(content, "Hi Done!");
        assert_eq!(p.steps.len(), 1);
        assert_eq!(p.steps[0].title, "Checking workspace layout");
        assert!(p.steps[0].raw.contains("Let's inspect files."));
        assert!(p.steps[0].done);
    }

    #[test]
    fn ignores_think_tag_inside_code_fence() {
        let mut p = ThinkingParser::new();
        let mut ev = p.push_content("```xml\n<think>literal</think>\n```");
        ev.extend(p.finish());
        assert!(p.steps.is_empty());
        let content: String = ev
            .iter()
            .filter_map(|e| match e {
                ThinkEvent::ContentDelta { delta } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert!(content.contains("<think>literal</think>"));
    }

    #[test]
    fn interleaves_reasoning_and_tool_steps() {
        let mut p = ThinkingParser::new();
        p.push_reasoning("Estimating memory split\nFits in 8 GB VRAM.\n");
        let tool_ev = p.break_for_tool("Reading Cargo.toml".into());
        assert!(matches!(tool_ev.last(), Some(ThinkEvent::StepStarted { kind: "tool", .. })));
        let done = p.complete_tool_step(1, "18 lines");
        assert_eq!(done, Some(ThinkEvent::StepCompleted { index: 1 }));
        assert_eq!(p.steps.len(), 2);
        assert_eq!(p.steps[0].kind, "thinking");
        assert_eq!(p.steps[1].kind, "tool");
        assert!(p.steps[1].done);
    }
}
