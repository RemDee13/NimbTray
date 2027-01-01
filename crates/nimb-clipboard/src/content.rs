use std::{fmt, path::PathBuf};

/// What an entry holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Text,
    Image,
    Files,
}

/// Which clipboard to use.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Board {
    /// The one the user copies to.
    #[default]
    System,
    /// A named pasteboard of macOS or selection of X11 that no other app looks at, for tests.
    Private(String),
}

/// The app that put something on the clipboard.
#[derive(Clone, PartialEq, Eq)]
pub struct SourceApp {
    /// Bundle identifier on macOS, executable file name such as `notepad.exe` on Windows, name of
    /// the desktop file without its ending on Linux.
    pub id: String,
}

/// Formatting that travels with a text. The bytes stay in the form the system uses.
#[derive(Clone, PartialEq, Eq)]
pub struct Rich {
    pub kind: RichKind,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RichKind {
    Html,
    Rtf,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Text {
    pub plain: String,
    pub rich: Vec<Rich>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Content {
    Text(Text),
    /// PNG file contents.
    Image(Vec<u8>),
    /// Absolute paths. The files themselves are never copied.
    Files(Vec<PathBuf>),
}

impl Content {
    pub fn text(plain: impl Into<String>) -> Self {
        Self::Text(Text { plain: plain.into(), rich: Vec::new() })
    }

    pub fn kind(&self) -> Kind {
        match self {
            Self::Text(_) => Kind::Text,
            Self::Image(_) => Kind::Image,
            Self::Files(_) => Kind::Files,
        }
    }

    /// Bytes this content takes in the history.
    pub fn size(&self) -> u64 {
        let bytes = match self {
            Self::Text(text) => {
                text.plain.len() + text.rich.iter().map(|rich| rich.data.len()).sum::<usize>()
            }
            Self::Image(png) => png.len(),
            Self::Files(paths) => paths.iter().map(|path| path.as_os_str().len()).sum(),
        };
        bytes as u64
    }

    /// The text without formatting, or one path per line. Images have none.
    pub fn plain_text(&self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text.plain.clone()),
            Self::Image(_) => None,
            Self::Files(paths) => {
                let lines: Vec<_> = paths.iter().map(|path| path.to_string_lossy()).collect();
                Some(lines.join("\n"))
            }
        }
    }
}

// Written by hand, so that a stray `{:?}` in a log cannot leak what the user copied.

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}({} bytes)", self.kind(), self.size())
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Text({} bytes, {} rich formats)", self.plain.len(), self.rich.len())
    }
}

impl fmt::Debug for Rich {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}({} bytes)", self.kind, self.data.len())
    }
}

impl fmt::Debug for SourceApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SourceApp(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_shows_no_user_data() {
        let rich = Rich { kind: RichKind::Html, data: b"<b>secret</b>".to_vec() };
        let text = Text { plain: "secret".into(), rich: vec![rich.clone()] };
        let source = SourceApp { id: "secret".into() };
        let shown = format!(
            "{:?} {:?} {:?} {:?} {:?}",
            Content::Text(text.clone()),
            Content::Files(vec!["/secret".into()]),
            text,
            rich,
            source
        );
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("Text(19 bytes)"), "{shown}");
    }

    #[test]
    fn plain_text_of_each_kind() {
        assert_eq!(Content::text("a").plain_text().as_deref(), Some("a"));
        assert_eq!(Content::Image(vec![1]).plain_text(), None);
        let files = Content::Files(vec!["/a".into(), "/b c".into()]);
        assert_eq!(files.plain_text().as_deref(), Some("/a\n/b c"));
    }
}
