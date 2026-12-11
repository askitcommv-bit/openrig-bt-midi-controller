//! Native text prompt dialog on Android; returns Err on desktop so the UI shows an inline field.

use std::sync::Mutex;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PromptKind {
    #[default]
    Text,
    #[allow(dead_code)]
    Number,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPrompt {
    pub tag: String,
    pub title: String,
    pub initial: String,
    pub hint: String,
    pub multiline: bool,
    pub max_len: u32,
    pub kind: PromptKind,
}

impl TextPrompt {
    pub fn new(tag: impl Into<String>, title: impl Into<String>, initial: impl Into<String>) -> Self {
        Self {
            tag: tag.into(),
            title: title.into(),
            initial: initial.into(),
            hint: String::new(),
            multiline: false,
            max_len: 0,
            kind: PromptKind::Text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextAnswer {
    pub tag: String,
    pub text: Option<String>,
}

static ANSWERS: Mutex<Vec<TextAnswer>> = Mutex::new(Vec::new());

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn push(tag: String, text: Option<String>) {
    ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).push(TextAnswer { tag, text });
    super::wake::wake();
}

pub fn request(p: TextPrompt) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return super::android::prompt::request(p);
    #[cfg(not(target_os = "android"))]
    {
        let _ = p;
        Err("no native text prompt on this platform".into())
    }
}

pub fn take_answers() -> Vec<TextAnswer> {
    std::mem::take(&mut *ANSWERS.lock().unwrap_or_else(|e| e.into_inner()))
}
