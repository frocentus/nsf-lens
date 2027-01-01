//! The events of the classes of Notes, for `On Event`.

use super::{Slot, I, L, OBJECT, S, V, VAL_V};

/// An event with its name in upper case.
#[derive(Debug)]
pub struct Event {
    pub class: &'static str,
    pub name: &'static str,
    pub number: u16,
    /// What the procedure gets behind the object that the event comes from.
    pub parameters: &'static [Parameter],
}

#[derive(Debug, Clone, Copy)]
pub enum Parameter {
    Value(Slot),
    /// An object of the class with this name.
    Object(&'static str),
}

use Parameter::{Object, Value};

/// Whether the event may go on, which the procedure can change.
const CONTINUE: &[Parameter] = &[Value(V)];
const TWO: &[Parameter] = &[Value(V), Value(V)];
const TEXT: Parameter = Value(S);
const EXCEPTION: &[Parameter] = &[Object("NOTESSAXEXCEPTION")];

macro_rules! events {
    ($($class:literal { $($name:literal $number:literal $parameters:expr),* $(,)? })*) => {
        &[$($(Event {
            class: $class,
            name: $name,
            number: $number,
            parameters: $parameters,
        }),*),*]
    };
}

/// The numbers were found like those of the members.
const EVENTS: &[Event] = events! {
    "NOTESUIDOCUMENT" {
        "ONUNLOAD" 0xC0 CONTINUE,
        "QUERYOPEN" 0xCA &[Value(I), Value(VAL_V), Value(V)],
        "POSTOPEN" 0xCB &[],
        "QUERYCLOSE" 0xCC CONTINUE,
        "QUERYMODECHANGE" 0xCD CONTINUE,
        "POSTMODECHANGE" 0xCE &[],
        "POSTRECALC" 0xCF &[],
        "QUERYSAVE" 0xD0 CONTINUE,
        "POSTSAVE" 0xD1 &[],
        "QUERYSEND" 0xEE CONTINUE,
        "POSTSEND" 0xEF &[],
        "QUERYRECALC" 0xF0 CONTINUE,
        "ONHELP" 0xF4 &[],
        "ONLOAD" 0xFE &[],
        "ONSUBMIT" 0xFF CONTINUE,
        "ONSIZE" 0x139 &[],
    }
    "NOTESUIVIEW" {
        "QUERYOPEN" 0xD1 CONTINUE,
        "POSTOPEN" 0xD2 &[],
        "QUERYCLOSE" 0xD3 CONTINUE,
        "QUERYRECALC" 0xD8 CONTINUE,
        "QUERYADDTOFOLDER" 0xD9 TWO,
        "QUERYPASTE" 0xDA CONTINUE,
        "QUERYDRAGDROP" 0xDB CONTINUE,
        "POSTPASTE" 0xDF &[],
        "POSTDRAGDROP" 0xE0 &[],
        "QUERYOPENDOCUMENT" 0xE1 CONTINUE,
        "REGIONDOUBLECLICK" 0xE2 &[],
        "QUERYENTRYRESIZE" 0xE3 CONTINUE,
        "POSTENTRYRESIZE" 0xE4 &[],
        "INVIEWEDIT" 0xE7 &[Value(I), Value(V), Value(V), Value(V)],
        "ONSELECT" 0xE8 &[],
        "ONSIZE" 0x138 &[],
    }
    "NOTESUIDATABASE" {
        "QUERYDOCUMENTDELETE" 0xDC CONTINUE,
        "QUERYDOCUMENTUNDELETE" 0xDD CONTINUE,
        "POSTDOCUMENTDELETE" 0xDE &[],
        "POSTOPEN" 0xE4 &[],
        "QUERYCLOSE" 0xE5 CONTINUE,
        "QUERYDRAGDROP" 0xE6 TWO,
        "POSTDRAGDROP" 0xE7 TWO,
        "QUERYDROPTOARCHIVE" 0x10A TWO,
        "POSTDROPTOARCHIVE" 0x10B TWO,
    }
    "NOTESUISCHEDULER" { "ONINTERVALCHANGE" 0x130 &[], "ONSUGGESTIONSAVAILABLE" 0x133 &[] }
    "NAVIGATOR" { "CLICK" 0xD4 &[] }
    "BUTTON" { "CLICK" 0xD5 &[], "OBJECTEXECUTE" 0xF1 CONTINUE }
    "FIELD" {
        "ENTERING" 0xD6 &[],
        "EXITING" 0xD7 &[],
        "ONCHANGE" 0xEC &[],
        "ONBLUR" 0x12C &[],
        "ONFOCUS" 0x12D &[],
    }
    "NOTESTIMER" { "ALARM" 0x644 &[] }
    "NOTESSAXPARSER" {
        "SAX_CHARACTERS" 0xC36 &[TEXT, Value(L)],
        "SAX_ENDDOCUMENT" 0xC37 &[],
        "SAX_ENDELEMENT" 0xC38 &[TEXT],
        "SAX_ERROR" 0xC39 EXCEPTION,
        "SAX_FATALERROR" 0xC3A EXCEPTION,
        "SAX_IGNORABLEWHITESPACE" 0xC3B &[TEXT, Value(L)],
        "SAX_NOTATIONDECL" 0xC3C &[TEXT, TEXT, TEXT],
        "SAX_PROCESSINGINSTRUCTION" 0xC3D &[TEXT, TEXT],
        "SAX_STARTDOCUMENT" 0xC3F &[],
        "SAX_STARTELEMENT" 0xC40 &[TEXT, Object("NOTESSAXATTRIBUTELIST")],
        "SAX_UNPARSEDENTITYDECL" 0xC41 &[TEXT, TEXT, TEXT, TEXT],
        "SAX_WARNING" 0xC42 EXCEPTION,
    }
};

impl Parameter {
    pub fn slot(self) -> Slot {
        match self {
            Value(slot) => slot,
            Object(class) => Slot {
                number: OBJECT,
                class: super::find(class),
            },
        }
    }
}

pub fn all() -> impl Iterator<Item = &'static Event> {
    EVENTS.iter()
}

pub fn event(index: usize) -> &'static Event {
    &EVENTS[index]
}

/// The number of an event in the list.
pub fn find(class: &str, name: &str) -> Option<usize> {
    let is_wanted = |event: &Event| event.class == class && event.name == name;
    EVENTS.iter().position(is_wanted)
}
