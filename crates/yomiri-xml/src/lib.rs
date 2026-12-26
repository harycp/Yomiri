//! XML events for in-memory book documents, catalogs and sync responses.
//! Preserve contiguous text across entity references without resolving external entities.

use std::borrow::Cow;

use events::{BytesText, Event};
pub use quick_xml::{XmlVersion, events};

pub struct Reader<'a> {
    xml: &'a str,
    inner: quick_xml::Reader<&'a [u8]>,
    pending: Option<Event<'a>>,
    trim: bool,
}

impl<'a> Reader<'a> {
    #[must_use]
    pub fn new(xml: &'a str) -> Self {
        let xml = xml.strip_prefix('\u{feff}').unwrap_or(xml);
        Self {
            xml,
            inner: quick_xml::Reader::from_str(xml),
            pending: None,
            trim: false,
        }
    }

    pub fn trim_text(&mut self, trim: bool) {
        self.trim = trim;
    }

    /// quick-xml emits a separate GeneralRef for every reference. Trim only
    /// after joining, so spaces on either side of a reference are preserved.
    pub fn read_event(&mut self) -> quick_xml::Result<Event<'a>> {
        if let Some(event) = self.pending.take() {
            return Ok(event);
        }
        let start = self.inner.buffer_position() as usize;
        match self.inner.read_event()? {
            Event::Text(_) | Event::GeneralRef(_) => {}
            event => return Ok(event),
        }
        let mut end = self.inner.buffer_position() as usize;
        loop {
            match self.inner.read_event()? {
                Event::Text(_) | Event::GeneralRef(_) => {
                    end = self.inner.buffer_position() as usize
                }
                event => {
                    self.pending = Some(event);
                    break;
                }
            }
        }
        let raw = &self.xml[start..end];
        let text = if self.trim {
            raw.trim_matches([' ', '\t', '\r', '\n'])
        } else {
            raw
        };
        if self.trim && text.is_empty() {
            return self.read_event();
        }
        Ok(Event::Text(BytesText::from_escaped(text)))
    }
}

/// Decode predefined XML entities and numeric character references once.
pub fn unescape<'a>(text: &'a BytesText<'_>) -> quick_xml::Result<Cow<'a, str>> {
    Ok(quick_xml::escape::unescape(
        std::str::from_utf8(text).map_err(quick_xml::encoding::EncodingError::from)?,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_references_before_trimming_and_keeps_the_next_tag() {
        let mut reader = Reader::new("\u{feff}<a>  新 &amp; &#x41;&#66;&amp;lt;  </a>\n<b/>");
        reader.trim_text(true);
        assert!(matches!(reader.read_event(), Ok(Event::Start(_))));
        let Event::Text(t) = reader.read_event().unwrap() else {
            panic!()
        };
        assert_eq!(unescape(&t).unwrap(), "新 & AB&lt;");
        assert!(matches!(reader.read_event(), Ok(Event::End(_))));
        assert!(matches!(reader.read_event(), Ok(Event::Empty(_))));
        assert!(matches!(reader.read_event(), Ok(Event::Eof)));
    }

    #[test]
    fn keeps_whitespace_and_does_not_expand_custom_entities() {
        let mut reader = Reader::new(" &lt;tag&gt; <![CDATA[a&b]]>&unknown;");
        let Event::Text(t) = reader.read_event().unwrap() else {
            panic!()
        };
        assert_eq!(unescape(&t).unwrap(), " <tag> ");
        assert!(matches!(reader.read_event(), Ok(Event::CData(_))));
        let Event::Text(t) = reader.read_event().unwrap() else {
            panic!()
        };
        assert!(unescape(&t).is_err());
    }
}
