//! A pretty JSON formatter that notes where image slots are written.
//!
//! The slots are the ones `jian_ops_schema::image_table`'s and
//! [`crate::asset_folder_shader`]'s visitors find in a parsed document:
//! `src` of image nodes, `url` of image fills and the uniforms of shader
//! fills, reached only through `children`, `fill`, `stroke` and `states`, so
//! free-form JSON that merely looks like an image is never noted.

use std::cell::Cell;
use std::io::{self, Write};
use std::ops::Range;

use serde_json::ser::{CompactFormatter, Formatter};

/// One image or shader fill, by the ranges of its JSON strings.
#[derive(Debug)]
pub(super) enum Slot {
    Image(Range<usize>),
    Shader {
        sksl: Range<usize>,
        /// Name and value of every string uniform.
        uniforms: Vec<(Range<usize>, Range<usize>)>,
    },
}

/// A serialized value and what its formatter noted.
#[derive(Default)]
pub(super) struct Scan {
    pub(super) text: Vec<u8>,
    pub(super) slots: Vec<Slot>,
    /// Where the root's and the pages' `children` arrays open, in order.
    pub(super) lists: Vec<usize>,
    /// Numbers a parse and re-serialization would write differently.
    pub(super) numbers: Vec<(Range<usize>, String)>,
}

/// The output buffer, telling the formatter how much is written.
pub(super) struct Tap<'a> {
    text: Vec<u8>,
    position: &'a Cell<usize>,
}

impl<'a> Tap<'a> {
    pub(super) fn new(position: &'a Cell<usize>) -> Self {
        Self {
            text: Vec::new(),
            position,
        }
    }

    pub(super) fn into_text(self) -> Vec<u8> {
        self.text
    }
}

impl Write for Tap<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_all(bytes)?;
        Ok(bytes.len())
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.text.extend_from_slice(bytes);
        self.position.set(self.text.len());
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What a value is to the image visitors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// The document object around the nodes.
    Document,
    Pages,
    Page,
    /// A `children` array of the document or a page.
    List,
    Node,
    Nodes,
    Fills,
    Fill,
    Uniforms,
    Stroke,
    States,
    /// One widget state's overrides.
    State,
    /// The `type` string of a node or fill.
    Type,
    /// An image node's `src` or image fill's `url`.
    Source,
    Sksl,
    Uniform,
    Other,
}

impl Place {
    /// The value of `key` in an object at `self`.
    fn field(self, key: &[u8]) -> Place {
        match (self, key) {
            (Place::Document, b"pages") => Place::Pages,
            (Place::Document | Place::Page, b"children") => Place::List,
            (Place::Node, b"children") => Place::Nodes,
            (Place::Node, b"states") => Place::States,
            (Place::Node, b"src") | (Place::Fill, b"url") => Place::Source,
            (Place::Node | Place::Fill, b"type") => Place::Type,
            (Place::Node | Place::State, b"stroke") => Place::Stroke,
            (Place::Node | Place::State | Place::Stroke, b"fill") => Place::Fills,
            (Place::Fill, b"sksl") => Place::Sksl,
            (Place::Fill, b"uniforms") => Place::Uniforms,
            _ => Place::Other,
        }
    }

    /// A value directly inside a container at `self` whatever its key.
    fn item(self) -> Place {
        match self {
            Place::Pages => Place::Page,
            Place::Nodes => Place::Node,
            Place::Fills => Place::Fill,
            Place::States => Place::State,
            Place::Uniforms => Place::Uniform,
            _ => Place::Other,
        }
    }

    fn is_array(self) -> bool {
        matches!(
            self,
            Place::Pages | Place::List | Place::Nodes | Place::Fills
        )
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Other,
    Image,
    Shader,
}

/// An open object or array.
struct Frame {
    place: Place,
    /// The place of the value written next.
    next: Place,
    /// Of a node or a fill, with the strings noted so far.
    kind: Kind,
    source: Option<Range<usize>>,
    sksl: Option<Range<usize>>,
    uniforms: Vec<(Range<usize>, Range<usize>)>,
}

/// `serde_json`'s pretty format (two spaces) starting at some depth.
pub(super) struct SlotFormatter<'a> {
    position: &'a Cell<usize>,
    scan: &'a mut Scan,
    indent: usize,
    has_value: bool,
    root: Place,
    open: Vec<Frame>,
    in_key: bool,
    /// Where the string being written starts.
    string: usize,
    /// The last key, kept for a uniform's name.
    key: Range<usize>,
    /// Bytes of the key that named the next place.
    named_by: usize,
}

impl<'a> SlotFormatter<'a> {
    pub(super) fn new(
        position: &'a Cell<usize>,
        scan: &'a mut Scan,
        root: Place,
        indent: usize,
    ) -> Self {
        Self {
            position,
            scan,
            indent,
            has_value: false,
            root,
            open: Vec::new(),
            in_key: false,
            string: 0,
            key: 0..0,
            named_by: 0,
        }
    }

    fn place(&self) -> Place {
        self.open.last().map_or(self.root, |frame| frame.next)
    }

    fn push(&mut self, is_array: bool) {
        let place = self.place();
        // A field that is not the container the visitors expect is not
        // entered.
        let place = if place.is_array() == is_array {
            place
        } else {
            Place::Other
        };
        self.open.push(Frame {
            place,
            next: place.item(),
            kind: Kind::Other,
            source: None,
            sksl: None,
            uniforms: Vec::new(),
        });
    }

    fn pop(&mut self) {
        let Some(frame) = self.open.pop() else {
            return;
        };
        match (frame.place, frame.kind) {
            (Place::Node | Place::Fill, Kind::Image) => {
                self.scan.slots.extend(frame.source.map(Slot::Image));
            }
            (Place::Fill, Kind::Shader) => {
                if let (Some(sksl), false) = (frame.sksl, frame.uniforms.is_empty()) {
                    self.scan.slots.push(Slot::Shader {
                        sksl,
                        uniforms: frame.uniforms,
                    });
                }
            }
            _ => {}
        }
    }

    fn string_value(&mut self) {
        let range = self.string..self.position.get();
        let place = self.place();
        if place == Place::Uniform {
            // Noted on the fill, one level above its uniforms.
            let name = self.key.clone();
            if let [.., fill, _] = &mut self.open[..] {
                fill.uniforms.push((name, range));
            }
            return;
        }
        let Some(frame) = self.open.last_mut() else {
            return;
        };
        match place {
            Place::Source => frame.source = Some(range),
            Place::Sksl => frame.sksl = Some(range),
            _ => {}
        }
    }

    fn new_line(&self, writer: &mut (impl ?Sized + Write), first: bool) -> io::Result<()> {
        const SPACES: &[u8; 64] = &[b' '; 64];
        writer.write_all(if first { b"\n" } else { b",\n" })?;
        let mut left = self.indent * 2;
        while left > 0 {
            let run = left.min(SPACES.len());
            writer.write_all(&SPACES[..run])?;
            left -= run;
        }
        Ok(())
    }

    fn close(&mut self, writer: &mut (impl ?Sized + Write), bracket: &[u8]) -> io::Result<()> {
        self.indent -= 1;
        if self.has_value {
            self.new_line(writer, true)?;
        }
        writer.write_all(bracket)?;
        self.pop();
        Ok(())
    }

    /// Note a number whose shortest text does not survive a parse: this
    /// build's `serde_json` reads some of them one step off, and a document
    /// with images has always been saved through a parse.
    fn number(&mut self, start: usize, text: &[u8]) -> io::Result<()> {
        let read: f64 = serde_json::from_slice(text)?;
        let again = serde_json::to_vec(&read)?;
        if again != text {
            let again = String::from_utf8(again).map_err(io::Error::other)?;
            self.scan.numbers.push((start..start + text.len(), again));
        }
        Ok(())
    }
}

/// Whole numbers this small are read exactly and written the same way.
fn is_plain(value: f64) -> bool {
    value.fract() == 0.0 && value.abs() < 1e12
}

impl Formatter for SlotFormatter<'_> {
    fn write_f32<W: ?Sized + Write>(&mut self, writer: &mut W, value: f32) -> io::Result<()> {
        if is_plain(value.into()) {
            return CompactFormatter.write_f32(writer, value);
        }
        let mut text = Vec::with_capacity(24);
        CompactFormatter.write_f32(&mut text, value)?;
        self.number(self.position.get(), &text)?;
        writer.write_all(&text)
    }

    fn write_f64<W: ?Sized + Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        if is_plain(value) {
            return CompactFormatter.write_f64(writer, value);
        }
        let mut text = Vec::with_capacity(24);
        CompactFormatter.write_f64(&mut text, value)?;
        self.number(self.position.get(), &text)?;
        writer.write_all(&text)
    }

    fn begin_string<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.string = self.position.get();
        writer.write_all(b"\"")
    }

    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        if self.in_key {
            // The names looked for hold nothing to escape, so they arrive
            // whole; a part of a longer key is overruled at its end.
            if let Some(frame) = self.open.last_mut() {
                if frame.place.item() == Place::Other {
                    frame.next = frame.place.field(fragment.as_bytes());
                    self.named_by = fragment.len();
                }
            }
        } else if let Some(frame) = self.open.last_mut() {
            if frame.next == Place::Type {
                frame.kind = match fragment {
                    "image" => Kind::Image,
                    "shader" => Kind::Shader,
                    _ => Kind::Other,
                };
            }
        }
        writer.write_all(fragment.as_bytes())
    }

    fn end_string<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b"\"")?;
        if !self.in_key {
            self.string_value();
        }
        Ok(())
    }

    fn begin_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.indent += 1;
        self.has_value = false;
        self.push(true);
        writer.write_all(b"[")?;
        if self.open.last().is_some_and(|f| f.place == Place::List) {
            self.scan.lists.push(self.position.get());
        }
        Ok(())
    }

    fn end_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.close(writer, b"]")
    }

    fn begin_array_value<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.new_line(writer, first)
    }

    fn end_array_value<W: ?Sized + Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.has_value = true;
        Ok(())
    }

    fn begin_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.indent += 1;
        self.has_value = false;
        self.push(false);
        writer.write_all(b"{")
    }

    fn end_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.close(writer, b"}")
    }

    fn begin_object_key<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.new_line(writer, first)?;
        self.in_key = true;
        self.named_by = 0;
        Ok(())
    }

    fn end_object_key<W: ?Sized + Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.in_key = false;
        self.key = self.string..self.position.get();
        if let Some(frame) = self.open.last_mut() {
            if frame.place.item() == Place::Other && self.key.len() != self.named_by + 2 {
                frame.next = Place::Other;
            }
        }
        Ok(())
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b": ")
    }

    fn end_object_value<W: ?Sized + Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.has_value = true;
        Ok(())
    }
}
