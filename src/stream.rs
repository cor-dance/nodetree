//! Incremental XML input: a document being built while its text arrives.

use alloc::boxed::Box;
use core::mem::ManuallyDrop;

use exi::dom::{Document, DocumentBuilder, NodeId};
use exi::grammar::{GrammarSet, Grammars};
use exi::strings::GlobalStrings;
use exi::xml::{XmlConfig, XmlReader};
use exi::Step;

use crate::ffi::Ret;

pub(crate) struct StreamState {
    reader: ManuallyDrop<XmlReader<'static, 4096>>,
    builder: ManuallyDrop<DocumentBuilder<'static>>,
    grammars: *mut Grammars<'static>,
    grammar_set: *mut GrammarSet,
}

impl StreamState {
    pub(crate) fn new(strings: &'static GlobalStrings) -> Ret<Self> {
        let grammar_set = Box::into_raw(Box::new(GrammarSet::schemaless()));
        // SAFETY: `grammar_set` and `strings` outlive `grammars` and `reader`.
        let grammars = unsafe {
            match (*grammar_set).attach(strings) {
                Ok(g) => Box::into_raw(Box::new(g)),
                Err(e) => {
                    drop(Box::from_raw(grammar_set));
                    return Err(e.into());
                }
            }
        };
        let reader = unsafe { XmlReader::new(XmlConfig::new(), &*grammars) };
        let builder = DocumentBuilder::new(strings);
        Ok(Self {
            reader: ManuallyDrop::new(reader),
            builder: ManuallyDrop::new(builder),
            grammars,
            grammar_set,
        })
    }

    pub(crate) fn document(&self) -> &Document<'static> {
        self.builder.document()
    }

    pub(crate) fn document_mut(&mut self) -> &mut Document<'static> {
        self.builder.document_mut()
    }

    /// The element being read, whose id the builder still uses.
    pub(crate) fn current(&self) -> Option<NodeId> {
        self.builder.current()
    }

    /// Feeds `data`, or marks EOF when `eof` is true, and drains the events
    /// there are. Returns whether the document is complete.
    pub(crate) fn feed(&mut self, mut data: &[u8], eof: bool) -> Ret<bool> {
        loop {
            if !data.is_empty() {
                let n = self.reader.feed(data);
                data = &data[n..];
            } else if eof {
                self.reader.end_input();
            }

            loop {
                match self.reader.next()? {
                    Step::Event(ev, meta) => self.builder.event_at(&ev, Some(&meta))?,
                    Step::NeedInput if data.is_empty() => return Ok(false),
                    Step::NeedInput => break,
                    Step::End => return Ok(true),
                }
            }
        }
    }
}

impl Drop for StreamState {
    fn drop(&mut self) {
        // SAFETY: Drop `reader` and `builder` before freeing `grammars` and `grammar_set`.
        unsafe {
            ManuallyDrop::drop(&mut self.reader);
            ManuallyDrop::drop(&mut self.builder);
            drop(Box::from_raw(self.grammars));
            drop(Box::from_raw(self.grammar_set));
        }
    }
}
