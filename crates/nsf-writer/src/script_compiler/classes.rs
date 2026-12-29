//! The classes of Notes, as far as scripts with them can be compiled.
//!
//! The numbers were found by compiling own scripts that use each member, and
//! reading the declarations in the result.

use super::types::Type;

/// The type of a result or of a parameter in a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// The number of the type and its flags.
    pub number: u16,
    /// The class of an object.
    pub class: Option<u8>,
}

/// Flags of a type.
const BY_VALUE: u16 = 0x0800;
const OPTIONAL: u16 = 0x0080;
/// A string for which other values are passed without a conversion.
const ANY_TEXT: u16 = 0x26;
/// The number of the type of objects.
pub const OBJECT: u16 = 0x0209;
/// Methods have this if they return an object of their own.
const NEW_OBJECT: u16 = 0x8209;
/// The result of methods that have none.
const NO_RESULT: u16 = 0x0A;

impl Slot {
    /// The type, or none if a method has no result.
    pub fn type_(self) -> Option<Type> {
        if let Some(class) = self.class {
            return Some(Type::Object(class));
        }
        match self.number & 0x7F {
            0 => Some(Type::Variant),
            1 => Some(Type::Integer),
            2 => Some(Type::Long),
            4 => Some(Type::Double),
            6 | ANY_TEXT => Some(Type::String),
            0x0D => Some(Type::Boolean),
            _ => None,
        }
    }

    pub fn is_by_value(self) -> bool {
        self.number & BY_VALUE != 0
    }

    pub fn is_optional(self) -> bool {
        self.number & OPTIONAL != 0
    }

    pub fn is_any_text(self) -> bool {
        self.number & 0x7F == ANY_TEXT
    }
}

/// A library of Notes with classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Library {
    /// Databases, documents and others that every script can use.
    Data,
    /// The windows of the client.
    Client,
    /// What the events of a design element are about.
    Design,
}

impl Library {
    pub fn name(self) -> &'static str {
        match self {
            Self::Data => "%LSXBE",
            Self::Client => "%LSXUI",
            Self::Design => "%LSIDE",
        }
    }

    /// The second byte of the GUIDs of its classes.
    pub fn guid(self) -> u8 {
        match self {
            Self::Data => 0x14,
            Self::Client => 0x15,
            Self::Design => 0x16,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A property that can only be read.
    Read,
    /// One that can also be set.
    Property,
    Method,
}

/// A property or a method.
#[derive(Debug)]
pub struct Member {
    pub kind: Kind,
    pub name: &'static str,
    pub number: u16,
    pub result: Slot,
    pub parameters: &'static [Slot],
    /// Has one more flag, whose meaning is not known.
    pub is_marked: bool,
}

#[derive(Debug)]
pub struct Class {
    pub name: &'static str,
    pub library: Library,
    /// Begins its GUID. The rest is the same for all classes of the library.
    pub guid: u8,
    /// The same for the class that it extends, or 0.
    pub base: u8,
    /// A number whose meaning is not known.
    pub number: u16,
    /// Whether names that are not members are items.
    pub has_items: bool,
    /// The number and parameters of `New`.
    pub new: Option<(u16, &'static [Slot])>,
    pub members: &'static [Member],
}

/// The class with a name in upper case.
pub fn find(name: &str) -> Option<u8> {
    let index = CLASSES.iter().position(|class| class.name == name)?;
    u8::try_from(index).ok()
}

pub fn class(index: u8) -> &'static Class {
    &CLASSES[usize::from(index)]
}

impl Class {
    pub fn member(&self, name: &str) -> Option<usize> {
        self.members.iter().position(|member| member.name == name)
    }
}

const fn slot(number: u16) -> Slot {
    Slot {
        number,
        class: None,
    }
}

const fn object(class: u8) -> Slot {
    Slot {
        number: OBJECT,
        class: Some(class),
    }
}

const fn object_value(class: u8) -> Slot {
    Slot {
        number: OBJECT | BY_VALUE,
        class: Some(class),
    }
}

const fn new_object(class: u8) -> Slot {
    Slot {
        number: NEW_OBJECT,
        class: Some(class),
    }
}

const fn read(name: &'static str, number: u16, result: Slot) -> Member {
    Member {
        kind: Kind::Read,
        name,
        number,
        result,
        parameters: &[],
        is_marked: false,
    }
}

const fn property(name: &'static str, number: u16, result: Slot) -> Member {
    Member {
        kind: Kind::Property,
        name,
        number,
        result,
        parameters: &[],
        is_marked: false,
    }
}

const fn method(
    name: &'static str,
    number: u16,
    result: Slot,
    parameters: &'static [Slot],
) -> Member {
    Member {
        kind: Kind::Method,
        name,
        number,
        result,
        parameters,
        is_marked: false,
    }
}

const fn marked(member: Member) -> Member {
    Member {
        is_marked: true,
        ..member
    }
}

const NOTHING: Slot = slot(NO_RESULT);
const V: Slot = slot(0);
const INTEGER: Slot = slot(1);
const LONG: Slot = slot(2);
const STRING: Slot = slot(6);
const BOOLEAN: Slot = slot(0x0D);
const OPT_V: Slot = slot(OPTIONAL);
const VAL_V: Slot = slot(BY_VALUE);
const I: Slot = slot(1 | BY_VALUE);
const L: Slot = slot(2 | BY_VALUE);
const S: Slot = slot(6 | BY_VALUE);
const OPT_I: Slot = slot(1 | BY_VALUE | OPTIONAL);
const OPT_S: Slot = slot(6 | BY_VALUE | OPTIONAL);
const OPT_L: Slot = slot(2 | BY_VALUE | OPTIONAL);
const OPT_D: Slot = slot(4 | BY_VALUE | OPTIONAL);
const OPT_VAL_V: Slot = slot(BY_VALUE | OPTIONAL);
const TEXT: Slot = slot(ANY_TEXT | BY_VALUE);
const OPT_TEXT: Slot = slot(ANY_TEXT | BY_VALUE | OPTIONAL);

/// The place of each class in the list.
const SESSION: u8 = 0;
const DATABASE: u8 = 1;
const DOCUMENT: u8 = 2;
const ITEM: u8 = 3;
const VIEW: u8 = 4;
const DOCUMENTCOLLECTION: u8 = 5;
const DATETIME: u8 = 6;
const NAME: u8 = 7;
const AGENT: u8 = 8;
const ACL: u8 = 9;
const COLOROBJECT: u8 = 10;
const DATERANGE: u8 = 11;
const DBDIRECTORY: u8 = 12;
const DOMINOQUERY: u8 = 13;
const DOMPARSER: u8 = 14;
const DXLEXPORTER: u8 = 15;
const DXLIMPORTER: u8 = 16;
const EMBEDDEDOBJECT: u8 = 17;
const FORM: u8 = 18;
const INTERNATIONAL: u8 = 19;
const LOG: u8 = 20;
const MIMEENTITY: u8 = 21;
const NEWSLETTER: u8 = 22;
const NOTECOLLECTION: u8 = 23;
const OUTLINE: u8 = 24;
const REPLICATION: u8 = 25;
const RICHTEXTITEM: u8 = 26;
const RICHTEXTPARAGRAPHSTYLE: u8 = 27;
const RICHTEXTSTYLE: u8 = 28;
const STREAM: u8 = 29;
const TIMER: u8 = 30;
const VIEWENTRY: u8 = 31;
const VIEWENTRYCOLLECTION: u8 = 32;
const VIEWNAVIGATOR: u8 = 33;
const UIDATABASE: u8 = 35;
const UIDOCUMENT: u8 = 36;
const UIVIEW: u8 = 37;

/// Members of `NotesDocument` that cannot be compiled yet. They are no items.
pub const OTHER_DOCUMENT_MEMBERS: &[&str] = &[
    "CLOSEMIMEENTITIES",
    "CONVERTTOMIME",
    "ENCRYPT",
    "GENERATEMESSAGEID",
    "GETRECEIVEDITEMTEXT",
    "LOCK",
    "PUTINFOLDERBYUNID",
    "REMOVEFROMFOLDERBYUNID",
];

static CLASSES: [Class; 42] = [
    Class {
        name: "NOTESSESSION",
        library: Library::Data,
        guid: 0x01,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x04B2, &[])),
        members: &[
            read("ADDRESSBOOKS", 0x04AE, V),
            read("COMMONUSERNAME", 0x04B1, STRING),
            property("CONVERTMIME", 0x04CA, V),
            method("CREATECOLOROBJECT", 0x0D5C, new_object(COLOROBJECT), &[]),
            method("CREATEDATERANGE", 0x04BE, new_object(DATERANGE), &[]),
            method("CREATEDATETIME", 0x04B9, new_object(DATETIME), &[S]),
            method(
                "CREATEDOMPARSER",
                0x04D3,
                new_object(DOMPARSER),
                &[OPT_V, OPT_V],
            ),
            method(
                "CREATEDXLEXPORTER",
                0x04CF,
                new_object(DXLEXPORTER),
                &[OPT_V, OPT_V],
            ),
            method(
                "CREATEDXLIMPORTER",
                0x04D0,
                new_object(DXLIMPORTER),
                &[OPT_V, OPT_V],
            ),
            method("CREATELOG", 0x04BA, new_object(LOG), &[S]),
            method("CREATENAME", 0x04C2, new_object(NAME), &[S, OPT_S]),
            method(
                "CREATENEWSLETTER",
                0x04BB,
                new_object(NEWSLETTER),
                &[object_value(DOCUMENTCOLLECTION)],
            ),
            method(
                "CREATERICHTEXTPARAGRAPHSTYLE",
                0x0754,
                new_object(RICHTEXTPARAGRAPHSTYLE),
                &[],
            ),
            method(
                "CREATERICHTEXTSTYLE",
                0x071A,
                new_object(RICHTEXTSTYLE),
                &[],
            ),
            method("CREATESTREAM", 0x0D5B, new_object(STREAM), &[]),
            method("CREATETIMER", 0x04C1, new_object(TIMER), &[]),
            read("CURRENTAGENT", 0x04A9, V),
            read("CURRENTDATABASE", 0x04A8, object(DATABASE)),
            read("DOCUMENTCONTEXT", 0x04C0, object(DOCUMENT)),
            read("EFFECTIVEUSERNAME", 0x04AB, STRING),
            method(
                "FREETIMESEARCH",
                0x04BF,
                V,
                &[object(DATERANGE), I, V, OPT_I],
            ),
            method("GETDATABASE", 0x04B8, new_object(DATABASE), &[S, S, OPT_V]),
            method("GETDBDIRECTORY", 0x04BC, new_object(DBDIRECTORY), &[S]),
            method("GETENVIRONMENTSTRING", 0x04B6, S, &[S, OPT_I]),
            method("GETENVIRONMENTVALUE", 0x04B5, V, &[S, OPT_I]),
            method(
                "GETUSERPOLICYSETTINGS",
                0x04D7,
                new_object(DOCUMENT),
                &[S, S, I, OPT_S, OPT_S],
            ),
            method("HASHPASSWORD", 0x0D5D, S, &[S]),
            read("HTTPURL", 0x0D60, STRING),
            read("INTERNATIONAL", 0x04BD, object(INTERNATIONAL)),
            read("ISONSERVER", 0x04AC, V),
            read("LASTEXITSTATUS", 0x04AD, LONG),
            read("LASTRUN", 0x04AA, V),
            read("NOTESBUILDVERSION", 0x0801, LONG),
            read("NOTESVERSION", 0x04B0, STRING),
            read("ORGDIRECTORYPATH", 0x04D6, STRING),
            read("PLATFORM", 0x04A7, STRING),
            method("RESOLVE", 0x0D5A, V, &[S]),
            read("SAVEDDATA", 0x04AF, object(DOCUMENT)),
            method("SENDCONSOLECOMMAND", 0x04D5, S, &[S, S]),
            method("SETENVIRONMENTVAR", 0x04B4, NOTHING, &[S, V, OPT_I]),
            method(
                "UPDATEPROCESSEDDOC",
                0x04B7,
                NOTHING,
                &[object_value(DOCUMENT)],
            ),
            read("URLDATABASE", 0x0D61, object(DATABASE)),
            read("USERGROUPNAMELIST", 0x0D5F, V),
            read("USERNAME", 0x04A6, STRING),
            read("USERNAMELIST", 0x086E, V),
            method("VERIFYPASSWORD", 0x0D5E, BOOLEAN, &[S, S]),
        ],
    },
    Class {
        name: "NOTESDATABASE",
        library: Library::Data,
        guid: 0x02,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x0412, &[S, S])),
        members: &[
            read("ACL", 0x03F9, object(ACL)),
            read("ACLACTIVITYLOG", 0x0DF1, V),
            read("AGENTS", 0x03F3, V),
            read("ALLDOCUMENTS", 0x0417, object(DOCUMENTCOLLECTION)),
            property("CATEGORIES", 0x03EA, V),
            method("COMPACT", 0x05DC, LONG, &[]),
            method("CREATE", 0x040A, NOTHING, &[S, S, I, OPT_I]),
            method("CREATECOPY", 0x0407, object(DATABASE), &[S, S, OPT_I]),
            read("CREATED", 0x03FA, V),
            method("CREATEDOCUMENT", 0x05E3, new_object(DOCUMENT), &[]),
            method(
                "CREATEDOCUMENTCOLLECTION",
                0x0F41,
                new_object(DOCUMENTCOLLECTION),
                &[],
            ),
            method("CREATEDOMINOQUERY", 0x1851, new_object(DOMINOQUERY), &[]),
            method(
                "CREATENOTECOLLECTION",
                0x0D7A,
                new_object(NOTECOLLECTION),
                &[I],
            ),
            method("CREATEOUTLINE", 0x0870, new_object(OUTLINE), &[S, OPT_I]),
            method("CREATEREPLICA", 0x0414, object(DATABASE), &[S, S]),
            read("CURRENTACCESSLEVEL", 0x05DE, INTEGER),
            property("DELAYUPDATES", 0x05EA, V),
            read("DESIGNTEMPLATENAME", 0x03EC, STRING),
            method("ENABLEFOLDER", 0x0873, NOTHING, &[S]),
            read("FILEFORMAT", 0x0DEA, INTEGER),
            read("FILENAME", 0x03ED, STRING),
            read("FILEPATH", 0x03EE, STRING),
            property("FOLDERREFERENCESENABLED", 0x05FA, V),
            read("FORMS", 0x05EB, V),
            method(
                "FTSEARCH",
                0x0403,
                new_object(DOCUMENTCOLLECTION),
                &[S, I, OPT_I, OPT_I],
            ),
            method("GETAGENT", 0x05E9, new_object(AGENT), &[S]),
            method(
                "GETALLREADDOCUMENTS",
                0x0D84,
                new_object(DOCUMENTCOLLECTION),
                &[OPT_S],
            ),
            method(
                "GETALLUNREADDOCUMENTS",
                0x0D85,
                new_object(DOCUMENTCOLLECTION),
                &[OPT_S],
            ),
            method("GETDOCUMENTBYID", 0x040D, new_object(DOCUMENT), &[S]),
            method("GETDOCUMENTBYUNID", 0x040E, new_object(DOCUMENT), &[S]),
            method(
                "GETDOCUMENTBYURL",
                0x05E6,
                new_object(DOCUMENT),
                &[S, OPT_I, OPT_I, OPT_S, OPT_S, OPT_S, OPT_S, OPT_S, OPT_I],
            ),
            method("GETFORM", 0x05EC, new_object(FORM), &[S]),
            method("GETOPTION", 0x0EC4, V, &[I]),
            method("GETOUTLINE", 0x086F, new_object(OUTLINE), &[S]),
            method(
                "GETPROFILEDOCCOLLECTION",
                0x0652,
                new_object(DOCUMENTCOLLECTION),
                &[OPT_S],
            ),
            method(
                "GETPROFILEDOCUMENT",
                0x05E8,
                new_object(DOCUMENT),
                &[S, OPT_S],
            ),
            marked(method(
                "GETURLHEADERINFO",
                0x05E7,
                S,
                &[S, S, OPT_S, OPT_S, OPT_S, OPT_S],
            )),
            method("GETVIEW", 0x0416, new_object(VIEW), &[S]),
            method("GRANTACCESS", 0x040F, NOTHING, &[S, I]),
            read("HTTPURL", 0x0F5B, STRING),
            read("ISDB2", 0x0F5F, V),
            read("ISDIRECTORYCATALOG", 0x0454, V),
            read("ISFTINDEXED", 0x03E8, V),
            property("ISINSERVICE", 0x0F44, BOOLEAN),
            read("ISLINK", 0x0DEE, V),
            property("ISMULTIDBSEARCH", 0x05ED, V),
            read("ISOPEN", 0x03F1, V),
            read("ISPRIVATEADDRESSBOOK", 0x03F8, V),
            read("ISPUBLICADDRESSBOOK", 0x03F7, V),
            read("LASTFIXUP", 0x0DEC, V),
            read("LASTFTINDEXED", 0x03F6, V),
            read("LASTMODIFIED", 0x03EF, V),
            property("LISTINDBCATALOG", 0x0F47, BOOLEAN),
            read("MANAGERS", 0x03F0, V),
            method("MARKFORDELETE", 0x0EF5, NOTHING, &[]),
            read("NOTESURL", 0x0F5A, STRING),
            method("OPEN", 0x0402, V, &[S, S]),
            method("OPENBYREPLICAID", 0x05E1, V, &[S, S]),
            method(
                "OPENIFMODIFIED",
                0x0408,
                INTEGER,
                &[S, S, object_value(DATETIME)],
            ),
            method("OPENMAIL", 0x0409, NOTHING, &[]),
            method("OPENURLDB", 0x05E5, V, &[]),
            method("OPENWITHFAILOVER", 0x05E4, V, &[S, S]),
            read("PARENT", 0x03F5, object(SESSION)),
            method("QUERYACCESS", 0x0410, INTEGER, &[S]),
            method("QUERYACCESSROLES", 0x0F48, V, &[S]),
            method("REMOVE", 0x040C, NOTHING, &[]),
            read("REPLICAID", 0x03F4, STRING),
            method("REPLICATE", 0x0419, V, &[S]),
            read("REPLICATIONINFO", 0x061C, object(REPLICATION)),
            method("REVOKEACCESS", 0x0411, NOTHING, &[S]),
            method(
                "SEARCH",
                0x0404,
                new_object(DOCUMENTCOLLECTION),
                &[S, object_value(DATETIME), I],
            ),
            read("SERVER", 0x05DD, STRING),
            method("SETOPTION", 0x0EC5, NOTHING, &[I, I]),
            property("SIZEQUOTA", 0x05E0, LONG),
            property("SIZEWARNING", 0x0DEB, LONG),
            read("TEMPLATENAME", 0x03EB, STRING),
            property("TITLE", 0x03E9, STRING),
            method("TRANSACTIONBEGIN", 0x1889, NOTHING, &[]),
            read("TYPE", 0x0EF3, INTEGER),
            property("UNDELETEEXPIRETIME", 0x0F49, INTEGER),
            read("UNPROCESSEDDOCUMENTS", 0x0418, object(DOCUMENTCOLLECTION)),
            method(
                "UNPROCESSEDFTSEARCH",
                0x0405,
                new_object(DOCUMENTCOLLECTION),
                &[S, I, OPT_I, OPT_I],
            ),
            method(
                "UNPROCESSEDSEARCH",
                0x0406,
                new_object(DOCUMENTCOLLECTION),
                &[S, object_value(DATETIME), I],
            ),
            method("UPDATEFTINDEX", 0x040B, NOTHING, &[I]),
            read("VIEWS", 0x03F2, V),
        ],
    },
    Class {
        name: "NOTESDOCUMENT",
        library: Library::Data,
        guid: 0x04,
        base: 0,
        number: 2,
        has_items: true,
        new: Some((0x048D, &[object(DATABASE)])),
        members: &[
            method("APPENDITEMVALUE", 0x0496, new_object(ITEM), &[S, V]),
            method("ATTACHVCARD", 0x0F01, NOTHING, &[VAL_V, OPT_S]),
            read("AUTHORS", 0x047B, V),
            read("COLUMNVALUES", 0x048C, V),
            method("COMPUTEWITHFORM", 0x04A2, V, &[I, I]),
            method("COPYALLITEMS", 0x049D, NOTHING, &[object(DOCUMENT), OPT_I]),
            method("COPYITEM", 0x0490, new_object(ITEM), &[object(ITEM), S]),
            method(
                "COPYTODATABASE",
                0x0498,
                object(DOCUMENT),
                &[object(DATABASE)],
            ),
            read("CREATED", 0x0477, V),
            method("CREATEMIMEENTITY", 0x095F, new_object(MIMEENTITY), &[OPT_S]),
            method("CREATEREPLYMESSAGE", 0x049B, object(DOCUMENT), &[I]),
            method("CREATERICHTEXTITEM", 0x04A5, new_object(RICHTEXTITEM), &[S]),
            read("EMBEDDEDOBJECTS", 0x0B86, V),
            property("ENCRYPTIONKEYS", 0x0489, V),
            property("ENCRYPTONSEND", 0x0483, V),
            read("FOLDERREFERENCES", 0x0B8D, V),
            // This one is not in the documentation.
            marked(property("FORMDBIDITEM", 0x0B92, STRING)),
            read("FTSEARCHSCORE", 0x0479, INTEGER),
            method("GETATTACHMENT", 0x04A4, new_object(EMBEDDEDOBJECT), &[S]),
            method("GETFIRSTITEM", 0x048E, new_object(ITEM), &[S]),
            method("GETITEMVALUE", 0x0495, V, &[S]),
            method("GETITEMVALUECUSTOMDATABYTES", 0x0F07, V, &[S, S]),
            method("GETITEMVALUEDATETIMEARRAY", 0x0F09, V, &[S]),
            method("GETMIMEENTITY", 0x095E, new_object(MIMEENTITY), &[OPT_S]),
            marked(method(
                "GETNEXTITEM",
                0x048F,
                new_object(ITEM),
                &[object(ITEM)],
            )),
            marked(method("GETREAD", 0x0F02, BOOLEAN, &[OPT_S])),
            read("HASEMBEDDED", 0x047F, V),
            method("HASITEM", 0x0492, INTEGER, &[S]),
            read("HTTPURL", 0x0EFD, STRING),
            read("ISDELETED", 0x0B8E, V),
            read("ISENCRYPTED", 0x0EFA, BOOLEAN),
            read("ISNEWNOTE", 0x047A, V),
            read("ISPROFILE", 0x0B88, V),
            read("ISRESPONSE", 0x0478, V),
            read("ISSIGNED", 0x0474, V),
            read("ISUIDOCOPEN", 0x0B87, V),
            read("ISVALID", 0x0B8F, V),
            read("ITEMS", 0x047E, V),
            read("KEY", 0x0B8A, STRING),
            read("LASTACCESSED", 0x0476, V),
            read("LASTMODIFIED", 0x0475, V),
            read("LOCKHOLDERS", 0x0EF6, V),
            method("LOCKPROVISIONAL", 0x0EF8, BOOLEAN, &[OPT_V]),
            method("MAKERESPONSE", 0x049F, NOTHING, &[object(DOCUMENT)]),
            method("MARKREAD", 0x0EFF, NOTHING, &[OPT_S]),
            method("MARKUNREAD", 0x0F00, NOTHING, &[OPT_S]),
            read("NAMEOFPROFILE", 0x0B89, STRING),
            read("NOTEID", 0x047C, STRING),
            read("NOTESURL", 0x0EFC, STRING),
            read("PARENTDATABASE", 0x0480, object(DATABASE)),
            read("PARENTDOCUMENTUNID", 0x0482, STRING),
            read("PARENTVIEW", 0x0481, object(VIEW)),
            method("PUTINFOLDER", 0x04A0, NOTHING, &[S, OPT_V]),
            method("REMOVE", 0x0493, INTEGER, &[I]),
            method("REMOVEFROMFOLDER", 0x04A1, NOTHING, &[S]),
            method("REMOVEITEM", 0x0491, NOTHING, &[S]),
            method("REMOVEPERMANENTLY", 0x095D, INTEGER, &[I]),
            method("RENDERTORTITEM", 0x049A, V, &[object(RICHTEXTITEM)]),
            method("REPLACEITEMVALUE", 0x0497, new_object(ITEM), &[S, V]),
            method(
                "REPLACEITEMVALUECUSTOMDATABYTES",
                0x0F08,
                new_object(ITEM),
                &[S, S, V],
            ),
            read("RESPONSES", 0x0488, object(DOCUMENTCOLLECTION)),
            method("SAVE", 0x0494, INTEGER, &[I, I, OPT_I]),
            property("SAVEMESSAGEONSEND", 0x0485, V),
            method("SEND", 0x049C, NOTHING, &[I, OPT_V]),
            read("SENTBYAGENT", 0x048A, V),
            method("SIGN", 0x0499, NOTHING, &[]),
            read("SIGNER", 0x0486, STRING),
            property("SIGNONSEND", 0x0484, V),
            read("SIZE", 0x048B, LONG),
            property("UNIVERSALID", 0x047D, STRING),
            method("UNLOCK", 0x0EF9, NOTHING, &[]),
            read("VERIFIER", 0x0487, STRING),
        ],
    },
    Class {
        name: "NOTESITEM",
        library: Library::Data,
        guid: 0x05,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x0428, &[object_value(DOCUMENT), S, V, OPT_I])),
        members: &[
            method("ABSTRACT", 0x042C, S, &[L, I, I]),
            method("APPENDTOTEXTLIST", 0x0558, NOTHING, &[V]),
            method("CONTAINS", 0x042B, V, &[VAL_V]),
            method(
                "COPYITEMTODOCUMENT",
                0x0429,
                object(ITEM),
                &[object_value(DOCUMENT), S],
            ),
            property("DATETIMEVALUE", 0x0427, object(DATETIME)),
            method("GETMIMEENTITY", 0x0473, new_object(MIMEENTITY), &[]),
            method("GETVALUECUSTOMDATABYTES", 0x0F17, V, &[S]),
            method("GETVALUEDATETIMEARRAY", 0x0F16, V, &[]),
            property("ISAUTHORS", 0x0426, V),
            property("ISENCRYPTED", 0x041E, V),
            property("ISNAMES", 0x0424, V),
            property("ISPROTECTED", 0x0421, V),
            property("ISREADERS", 0x0425, V),
            property("ISSIGNED", 0x041F, V),
            property("ISSUMMARY", 0x0420, V),
            property("LASTMODIFIED", 0x0444, V),
            property("NAME", 0x041A, STRING),
            property("PARENT", 0x0422, object(DOCUMENT)),
            method("REMOVE", 0x042A, NOTHING, &[]),
            property("SAVETODISK", 0x0443, V),
            method("SETVALUECUSTOMDATABYTES", 0x0F18, NOTHING, &[S, V]),
            property("TEXT", 0x0423, STRING),
            property("TYPE", 0x041B, LONG),
            property("VALUELENGTH", 0x041C, LONG),
            property("VALUES", 0x041D, V),
        ],
    },
    Class {
        name: "NOTESVIEW",
        library: Library::Data,
        guid: 0x03,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[
            property("ALIASES", 0x0518, V),
            read("ALLENTRIES", 0x051C, object(VIEWENTRYCOLLECTION)),
            property("AUTOUPDATE", 0x0517, V),
            property("BACKGROUNDCOLOR", 0x0786, INTEGER),
            method("CLEAR", 0x0514, NOTHING, &[]),
            read("COLUMNCOUNT", 0x0788, INTEGER),
            read("COLUMNS", 0x0506, V),
            read("CREATED", 0x0502, V),
            method("CREATEVIEWNAV", 0x060E, new_object(VIEWNAVIGATOR), &[]),
            method("CREATEVIEWNAVFROM", 0x060F, new_object(VIEWNAVIGATOR), &[V]),
            method(
                "CREATEVIEWNAVFROMCATEGORY",
                0x0612,
                new_object(VIEWNAVIGATOR),
                &[S],
            ),
            read("ENTRYCOUNT", 0x078F, LONG),
            method("FTSEARCH", 0x0511, LONG, &[S, OPT_I]),
            method(
                "GETALLDOCUMENTSBYKEY",
                0x051A,
                new_object(DOCUMENTCOLLECTION),
                &[V, OPT_I],
            ),
            method(
                "GETALLENTRIESBYKEY",
                0x0618,
                new_object(VIEWENTRYCOLLECTION),
                &[V, OPT_I],
            ),
            method(
                "GETALLREADENTRIES",
                0x0F98,
                new_object(VIEWENTRYCOLLECTION),
                &[OPT_S],
            ),
            method(
                "GETCHILD",
                0x050F,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            method(
                "GETDOCUMENTBYKEY",
                0x0510,
                new_object(DOCUMENT),
                &[V, OPT_I],
            ),
            method("GETENTRYBYKEY", 0x0617, new_object(VIEWENTRY), &[V, OPT_I]),
            method("GETFIRSTDOCUMENT", 0x0508, new_object(DOCUMENT), &[]),
            method("GETLASTDOCUMENT", 0x0509, new_object(DOCUMENT), &[]),
            method(
                "GETNEXTDOCUMENT",
                0x050A,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            method(
                "GETNEXTSIBLING",
                0x050D,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            method("GETNTHDOCUMENT", 0x050C, new_object(DOCUMENT), &[L]),
            method(
                "GETPARENTDOCUMENT",
                0x0515,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            method(
                "GETPREVDOCUMENT",
                0x050B,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            method(
                "GETPREVSIBLING",
                0x050E,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            read("HEADERLINES", 0x0783, INTEGER),
            read("HTTPURL", 0x0F11, STRING),
            read("ISCALENDAR", 0x0519, V),
            read("ISCATEGORIZED", 0x0787, V),
            read("ISCONFLICT", 0x0781, V),
            property("ISDEFAULTVIEW", 0x0505, V),
            read("ISFOLDER", 0x0507, V),
            property("ISHIERARCHICAL", 0x0780, V),
            read("ISMODIFIED", 0x0785, V),
            read("ISPRIVATE", 0x051E, V),
            property("ISPROHIBITDESIGNREFRESH", 0x0838, BOOLEAN),
            read("LASTMODIFIED", 0x0501, V),
            read("LOCKHOLDERS", 0x0F0A, V),
            property("NAME", 0x0500, STRING),
            read("NOTESURL", 0x0F10, STRING),
            read("PARENT", 0x0504, object(DATABASE)),
            property("PROTECTREADERS", 0x051D, V),
            property("READERS", 0x0516, V),
            method("REFRESH", 0x0512, NOTHING, &[]),
            method("REMOVE", 0x0513, NOTHING, &[]),
            method("REMOVECOLUMN", 0x0839, NOTHING, &[OPT_V]),
            read("ROWLINES", 0x0782, INTEGER),
            property("SELECTIONFORMULA", 0x0837, STRING),
            method("SETALIASES", 0x083A, LONG, &[S]),
            property("SPACING", 0x0784, INTEGER),
            read("TOPLEVELENTRYCOUNT", 0x0789, INTEGER),
            read("UNIVERSALID", 0x0503, STRING),
            method("UNLOCK", 0x0F0D, NOTHING, &[]),
            read("VIEWINHERITEDNAME", 0x052E, STRING),
        ],
    },
    Class {
        name: "NOTESDOCUMENTCOLLECTION",
        library: Library::Data,
        guid: 0x0B,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[
            method("ADDDOCUMENT", 0x0542, NOTHING, &[object_value(DOCUMENT)]),
            method("CLONE", 0x182F, object(DOCUMENTCOLLECTION), &[]),
            method("CONTAINS", 0x1830, BOOLEAN, &[V]),
            read("COUNT", 0x0532, LONG),
            method("DELETEDOCUMENT", 0x0543, NOTHING, &[object_value(DOCUMENT)]),
            method("FTSEARCH", 0x053B, NOTHING, &[S, I]),
            method(
                "GETDOCUMENT",
                0x0544,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            method("GETFIRSTDOCUMENT", 0x0536, new_object(DOCUMENT), &[]),
            method("GETLASTDOCUMENT", 0x0537, new_object(DOCUMENT), &[]),
            method(
                "GETNEXTDOCUMENT",
                0x0538,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            method("GETNTHDOCUMENT", 0x053A, new_object(DOCUMENT), &[L]),
            method(
                "GETPREVDOCUMENT",
                0x0539,
                new_object(DOCUMENT),
                &[object_value(DOCUMENT)],
            ),
            method("INTERSECT", 0x0F90, NOTHING, &[V]),
            read("ISSORTED", 0x0533, V),
            method("MARKALLREAD", 0x0F8C, NOTHING, &[OPT_S]),
            method("MARKALLUNREAD", 0x0F8D, NOTHING, &[OPT_S]),
            method("MERGE", 0x0F8E, NOTHING, &[V]),
            read("PARENT", 0x0535, object(DATABASE)),
            method("PUTALLINFOLDER", 0x0540, NOTHING, &[S, OPT_V]),
            read("QUERY", 0x0534, STRING),
            method("REMOVEALL", 0x053C, NOTHING, &[I]),
            method("REMOVEALLFROMFOLDER", 0x0541, NOTHING, &[S]),
            method("STAMPALL", 0x053E, NOTHING, &[S, V]),
            method("SUBTRACT", 0x0F8F, NOTHING, &[V]),
            read("UNTILTIME", 0x0D82, object(DATETIME)),
            method("UPDATEALL", 0x053D, NOTHING, &[]),
        ],
    },
    Class {
        name: "NOTESDATETIME",
        library: Library::Data,
        guid: 0x08,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x04F2, &[S])),
        members: &[
            method("ADJUSTDAY", 0x04F6, NOTHING, &[I, OPT_I]),
            method("ADJUSTHOUR", 0x04F5, NOTHING, &[I, OPT_I]),
            method("ADJUSTMINUTE", 0x04F4, NOTHING, &[I, OPT_I]),
            method("ADJUSTMONTH", 0x04F7, NOTHING, &[I, OPT_I]),
            method("ADJUSTSECOND", 0x04F3, NOTHING, &[I, OPT_I]),
            method("ADJUSTYEAR", 0x04F8, NOTHING, &[I, OPT_I]),
            method("CONVERTTOZONE", 0x04FD, NOTHING, &[I, I]),
            read("DATEONLY", 0x04FF, STRING),
            read("GMTTIME", 0x04ED, STRING),
            read("ISDST", 0x04F1, INTEGER),
            read("ISVALIDDATE", 0x082B, INTEGER),
            property("LOCALTIME", 0x04EC, STRING),
            read("LSGMTTIME", 0x04EF, V),
            property("LSLOCALTIME", 0x04EE, V),
            method("SETANYDATE", 0x04FB, NOTHING, &[]),
            method("SETANYTIME", 0x04FA, NOTHING, &[]),
            method("SETNOW", 0x04F9, NOTHING, &[]),
            method("TIMEDIFFERENCE", 0x04FC, LONG, &[object_value(DATETIME)]),
            read("TIMEONLY", 0x076C, STRING),
            read("TIMEZONE", 0x04F0, INTEGER),
            read("ZONETIME", 0x04FE, STRING),
        ],
    },
    Class {
        name: "NOTESNAME",
        library: Library::Data,
        guid: 0x13,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x0665, &[S, OPT_S])),
        members: &[
            read("ABBREVIATED", 0x0655, STRING),
            read("ADDR821", 0x086C, STRING),
            read("ADMD", 0x0654, STRING),
            read("CANONICAL", 0x0657, STRING),
            read("COMMON", 0x0658, STRING),
            read("COUNTRY", 0x0656, STRING),
            read("GENERATION", 0x0661, STRING),
            read("GIVEN", 0x0659, STRING),
            read("INITIALS", 0x065A, STRING),
            read("ISHIERARCHICAL", 0x0664, V),
            read("KEYWORD", 0x0663, STRING),
            read("LANGUAGE", 0x0666, STRING),
            read("ORGANIZATION", 0x065B, STRING),
            read("ORGUNIT1", 0x065C, STRING),
            read("ORGUNIT2", 0x065D, STRING),
            read("ORGUNIT3", 0x065E, STRING),
            read("ORGUNIT4", 0x065F, STRING),
            read("PRMD", 0x0660, STRING),
            read("SURNAME", 0x0662, STRING),
        ],
    },
    Class {
        name: "NOTESAGENT",
        library: Library::Data,
        guid: 0x09,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[
            read("COMMENT", 0x045C, STRING),
            read("COMMONOWNER", 0x045F, STRING),
            marked(method(
                "GETPERFORMANCEDOCUMENT",
                0x046A,
                new_object(DOCUMENT),
                &[],
            )),
            read("HASRUNSINCEMODIFIED", 0x0468, V),
            read("HTTPURL", 0x0472, STRING),
            read("ISACTIVATABLE", 0x0470, V),
            property("ISENABLED", 0x0459, V),
            read("ISNOTESAGENT", 0x0466, V),
            read("ISPUBLIC", 0x045E, V),
            read("ISWEBAGENT", 0x0467, V),
            read("LASTRUN", 0x0458, V),
            read("LOCKHOLDERS", 0x046C, V),
            method("LOCKPROVISIONAL", 0x046E, BOOLEAN, &[OPT_V]),
            read("NAME", 0x0456, STRING),
            read("NOTESURL", 0x0471, STRING),
            read("ONBEHALFOF", 0x046B, STRING),
            read("OWNER", 0x0457, STRING),
            read("PARAMETERDOCID", 0x0469, STRING),
            read("PARENT", 0x045D, object(DATABASE)),
            read("QUERY", 0x045B, STRING),
            method("REMOVE", 0x0461, NOTHING, &[]),
            method("RUN", 0x0460, INTEGER, &[OPT_S]),
            method("RUNONSERVER", 0x0463, INTEGER, &[OPT_S]),
            method(
                "RUNWITHDOCUMENTCONTEXT",
                0x0827,
                INTEGER,
                &[object(DOCUMENT), OPT_S],
            ),
            method("SAVE", 0x0462, NOTHING, &[]),
            property("SERVERNAME", 0x045A, STRING),
            read("TARGET", 0x0465, INTEGER),
            read("TRIGGER", 0x0464, INTEGER),
            method("UNLOCK", 0x046F, NOTHING, &[]),
        ],
    },
    Class {
        name: "NOTESACL",
        library: Library::Data,
        guid: 0x0D,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESCOLOROBJECT",
        library: Library::Data,
        guid: 0x52,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESDATERANGE",
        library: Library::Data,
        guid: 0x16,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESDBDIRECTORY",
        library: Library::Data,
        guid: 0x0A,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x04DA, &[S])),
        members: &[],
    },
    Class {
        name: "NOTESDOMINOQUERY",
        library: Library::Data,
        guid: 0x7A,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESDOMPARSER",
        library: Library::Data,
        guid: 0x3D,
        base: 0x41,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESDXLEXPORTER",
        library: Library::Data,
        guid: 0x37,
        base: 0x41,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESDXLIMPORTER",
        library: Library::Data,
        guid: 0x38,
        base: 0x41,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESEMBEDDEDOBJECT",
        library: Library::Data,
        guid: 0x10,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESFORM",
        library: Library::Data,
        guid: 0x14,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESINTERNATIONAL",
        library: Library::Data,
        guid: 0x15,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESLOG",
        library: Library::Data,
        guid: 0x0C,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x0525, &[S])),
        members: &[],
    },
    Class {
        name: "NOTESMIMEENTITY",
        library: Library::Data,
        guid: 0x32,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESNEWSLETTER",
        library: Library::Data,
        guid: 0x07,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x04C7, &[object_value(DOCUMENTCOLLECTION)])),
        members: &[],
    },
    Class {
        name: "NOTESNOTECOLLECTION",
        library: Library::Data,
        guid: 0x36,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESOUTLINE",
        library: Library::Data,
        guid: 0x31,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESREPLICATION",
        library: Library::Data,
        guid: 0x2B,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESRICHTEXTITEM",
        library: Library::Data,
        guid: 0x06,
        base: 0x05,
        number: 2,
        has_items: false,
        new: Some((0x0549, &[object_value(DOCUMENT), S])),
        members: &[],
    },
    Class {
        name: "NOTESRICHTEXTPARAGRAPHSTYLE",
        library: Library::Data,
        guid: 0x1D,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESRICHTEXTSTYLE",
        library: Library::Data,
        guid: 0x1A,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESSTREAM",
        library: Library::Data,
        guid: 0x4F,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESTIMER",
        library: Library::Data,
        guid: 0x12,
        base: 0,
        number: 2,
        has_items: false,
        new: Some((0x0643, &[OPT_I, OPT_S])),
        members: &[],
    },
    Class {
        name: "NOTESVIEWENTRY",
        library: Library::Data,
        guid: 0x1B,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESVIEWENTRYCOLLECTION",
        library: Library::Data,
        guid: 0x1C,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESVIEWNAVIGATOR",
        library: Library::Data,
        guid: 0x2C,
        base: 0,
        number: 2,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NOTESUIWORKSPACE",
        library: Library::Client,
        guid: 0x02,
        base: 0,
        number: 0x000A,
        has_items: false,
        new: Some((0x0600, &[])),
        members: &[
            marked(method("ADDBOOKMARK", 0x0608, V, &[TEXT])),
            method("ADDDATABASE", 0x05F8, NOTHING, &[TEXT, TEXT]),
            marked(method("ADDDATABASETOPORTFOLIO", 0x0607, NOTHING, &[])),
            method("CHECKALARMS", 0x0605, NOTHING, &[]),
            method(
                "COMPOSEDOCUMENT",
                0x05FC,
                new_object(UIDOCUMENT),
                &[OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_D, OPT_D, OPT_VAL_V],
            ),
            marked(method("CREATE_DIALENTRY_DIALOG", 0x07A2, NOTHING, &[TEXT])),
            read("CURRENTCALENDARDATETIME", 0x05DF, V),
            read("CURRENTDATABASE", 0x05E4, object(UIDATABASE)),
            read("CURRENTDOCUMENT", 0x05E2, object(UIDOCUMENT)),
            read("CURRENTVIEW", 0x05E3, object(UIVIEW)),
            method(
                "DIALOGBOX",
                0x05FA,
                V,
                &[
                    TEXT, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V,
                    OPT_TEXT, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V,
                ],
            ),
            method(
                "EDITDOCUMENT",
                0x05FB,
                new_object(UIDOCUMENT),
                &[
                    OPT_VAL_V, OPT_VAL_V, OPT_VAL_V, OPT_TEXT, OPT_VAL_V, OPT_VAL_V,
                ],
            ),
            method(
                "EDITPROFILE",
                0x0603,
                new_object(UIDOCUMENT),
                &[TEXT, OPT_TEXT],
            ),
            method("ENABLEALARMS", 0x0606, NOTHING, &[VAL_V]),
            method("FOLDER", 0x073E, V, &[OPT_TEXT, OPT_VAL_V]),
            method("GETCURRENTDATABASE", 0x05F9, new_object(UIDATABASE), &[]),
            method("GETLISTOFTUNES", 0x0609, V, &[]),
            marked(method("GET_DIALENTRY_INFO", 0x07A3, V, &[TEXT, TEXT])),
            marked(method("GET_DIALENTRY_LIST", 0x07A1, V, &[TEXT])),
            read("ISEMBEDDEDINSIDEWCT", 0x0622, V),
            method(
                "OPENDATABASE",
                0x05FF,
                NOTHING,
                &[TEXT, TEXT, OPT_TEXT, OPT_TEXT, OPT_VAL_V, OPT_VAL_V],
            ),
            method(
                "OPENFILEDIALOG",
                0x060D,
                V,
                &[VAL_V, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT],
            ),
            method("OPENFRAMESET", 0x07A6, NOTHING, &[TEXT]),
            method("OPENPAGE", 0x07A5, NOTHING, &[TEXT]),
            method("OUTLINERELOAD", 0x0625, NOTHING, &[TEXT, TEXT]),
            method(
                "PICKLISTCOLLECTION",
                0x060C,
                new_object(DOCUMENTCOLLECTION),
                &[
                    I, OPT_I, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT,
                ],
            ),
            method(
                "PICKLISTSTRINGS",
                0x060B,
                V,
                &[
                    I, OPT_I, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_I, OPT_TEXT,
                ],
            ),
            method("PLAYTUNE", 0x060A, NOTHING, &[TEXT]),
            method("PROMPT", 0x073D, V, &[I, TEXT, TEXT, OPT_V, OPT_V]),
            method("REFRESHPARENTNOTE", 0x061D, NOTHING, &[]),
            method("RELOADWINDOW", 0x07A7, NOTHING, &[]),
            method(
                "SAVEFILEDIALOG",
                0x073A,
                V,
                &[VAL_V, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT],
            ),
            method("SETCURRENTLOCATION", 0x073C, NOTHING, &[OPT_TEXT]),
            method("SETTARGETFRAME", 0x07A4, NOTHING, &[TEXT]),
            method(
                "URLOPEN",
                0x0604,
                V,
                &[
                    OPT_TEXT, OPT_I, OPT_VAL_V, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_TEXT,
                    OPT_VAL_V,
                ],
            ),
            method("USELSX", 0x0601, NOTHING, &[TEXT]),
            method("VIEWREBUILD", 0x0620, NOTHING, &[OPT_VAL_V, OPT_VAL_V]),
            method(
                "VIEWREBUILDBYDBID",
                0x07DA,
                NOTHING,
                &[TEXT, OPT_TEXT, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V],
            ),
            method("VIEWREFRESH", 0x0602, NOTHING, &[]),
            method(
                "VIEWREFRESHBYDBID",
                0x07D9,
                NOTHING,
                &[TEXT, OPT_TEXT, OPT_VAL_V],
            ),
        ],
    },
    Class {
        name: "NOTESUIDATABASE",
        library: Library::Client,
        guid: 0x03,
        base: 0,
        number: 0x000A,
        has_items: false,
        new: None,
        members: &[
            method("CLOSE", 0x0641, NOTHING, &[]),
            read("DATABASE", 0x061B, object(DATABASE)),
            read("DOCUMENTS", 0x061C, object(DOCUMENTCOLLECTION)),
            marked(method("EDITARCHIVESETTINGS", 0x0668, LONG, &[OPT_VAL_V])),
            method("OPENNAVIGATOR", 0x0667, NOTHING, &[TEXT, OPT_VAL_V]),
            method(
                "OPENVIEW",
                0x063F,
                NOTHING,
                &[TEXT, OPT_TEXT, OPT_VAL_V, OPT_VAL_V],
            ),
        ],
    },
    Class {
        name: "NOTESUIDOCUMENT",
        library: Library::Client,
        guid: 0x04,
        base: 0,
        number: 0x000A,
        has_items: false,
        new: None,
        members: &[
            property("AUTORELOAD", 0x06AF, V),
            method("CATEGORIZE", 0x06DC, NOTHING, &[OPT_TEXT]),
            method("CLEAR", 0x06EE, NOTHING, &[]),
            method("CLOSE", 0x06D7, NOTHING, &[OPT_V]),
            method("COLLAPSEALLSECTIONS", 0x06F2, NOTHING, &[]),
            method("COPY", 0x06EB, NOTHING, &[]),
            method("CREATEOBJECT", 0x06F5, V, &[OPT_TEXT, OPT_TEXT, OPT_TEXT]),
            read("CURRENTFIELD", 0x06AD, STRING),
            method("CUT", 0x06EC, NOTHING, &[]),
            method("DELETEDOCUMENT", 0x06E9, NOTHING, &[]),
            marked(method("DELETESIGNATURE", 0x07DD, NOTHING, &[])),
            method("DESELECTALL", 0x06F0, NOTHING, &[]),
            read("DIALOGBOXCANCELED", 0x06B1, V),
            read("DOCUMENT", 0x06A8, object(DOCUMENT)),
            property("EDITMODE", 0x06A5, V),
            method("EXPANDALLSECTIONS", 0x06F1, NOTHING, &[]),
            method("FIELDAPPENDTEXT", 0x06E1, NOTHING, &[TEXT, TEXT]),
            method("FIELDCLEAR", 0x06E2, NOTHING, &[OPT_TEXT]),
            method("FIELDCONTAINS", 0x06F4, V, &[TEXT, TEXT]),
            method("FIELDGETTEXT", 0x06DF, S, &[OPT_TEXT]),
            property("FIELDHELP", 0x06AC, V),
            method("FIELDSETTEXT", 0x06E0, NOTHING, &[TEXT, TEXT]),
            method(
                "FINDFREETIMEDIALOG",
                0x06F3,
                NOTHING,
                &[TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT],
            ),
            method(
                "FINDFREETIMEDIALOGEX",
                0x0701,
                V,
                &[V, V, V, V, V, V, V, TEXT, TEXT],
            ),
            method(
                "FINDSTRING",
                0x06FF,
                NOTHING,
                &[
                    OPT_TEXT, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V, OPT_VAL_V,
                    OPT_VAL_V, OPT_VAL_V, OPT_VAL_V,
                ],
            ),
            method("FORWARD", 0x06DB, NOTHING, &[]),
            method("GETOBJECT", 0x06F6, V, &[TEXT]),
            method("GETSCHEDULEROBJECT", 0x07AA, V, &[TEXT]),
            method("GETSELECTEDTEXT", 0x0700, S, &[OPT_TEXT]),
            method("GOTOBOTTOM", 0x06E8, NOTHING, &[]),
            method("GOTOFIELD", 0x06E4, NOTHING, &[TEXT]),
            method("GOTONEXTFIELD", 0x06E5, NOTHING, &[]),
            method("GOTOPREVFIELD", 0x06E6, NOTHING, &[]),
            method("GOTOTOP", 0x06E7, NOTHING, &[]),
            property("HIDDENCHARS", 0x06AB, V),
            property("HORZSCROLLBAR", 0x06AA, V),
            method("IMPORT", 0x0704, NOTHING, &[OPT_TEXT, OPT_TEXT]),
            method("IMPORTITEM", 0x07DB, NOTHING, &[VAL_V, TEXT]),
            marked(method(
                "IMPORTSIGNATURE",
                0x07DE,
                NOTHING,
                &[OPT_TEXT, OPT_TEXT],
            )),
            read("INPREVIEWPANE", 0x06B0, V),
            method("INSERTTEXT", 0x06EA, NOTHING, &[TEXT]),
            read("ISNEWDOC", 0x06AE, V),
            read("MODIFIEDSINCESAVED", 0x07A9, V),
            marked(method(
                "NAVBARSETPREVNEXTSTATE",
                0x07A8,
                NOTHING,
                &[LONG, VAL_V],
            )),
            method("NAVBARSETTEXT", 0x06FE, NOTHING, &[TEXT, OPT_TEXT]),
            method("NAVBARSPINNERSTART", 0x06FC, NOTHING, &[]),
            method("NAVBARSPINNERSTOP", 0x06FD, NOTHING, &[]),
            marked(read("PARENTVIEWNAME", 0x06B2, TEXT)),
            method("PASTE", 0x06ED, NOTHING, &[]),
            property("PREVIEWDOCLINK", 0x06A7, V),
            property("PREVIEWPARENTDOC", 0x06A6, V),
            method(
                "PRINT",
                0x06DD,
                NOTHING,
                &[OPT_I, OPT_I, OPT_I, OPT_VAL_V, OPT_TEXT],
            ),
            method("REFRESH", 0x06D8, NOTHING, &[OPT_V, OPT_V, OPT_V]),
            method("REFRESHHIDEFORMULAS", 0x06F7, NOTHING, &[]),
            method("RELOAD", 0x06DE, NOTHING, &[]),
            property("RULER", 0x06A9, V),
            method("SAVE", 0x06D9, NOTHING, &[]),
            method("SAVENEWVERSION", 0x06E3, NOTHING, &[]),
            method("SELECTALL", 0x06EF, NOTHING, &[]),
            method("SEND", 0x06DA, NOTHING, &[]),
            method("SPELLCHECK", 0x05E5, NOTHING, &[]),
            read("WINDOWTITLE", 0x06A4, STRING),
        ],
    },
    Class {
        name: "NOTESUIVIEW",
        library: Library::Client,
        guid: 0x06,
        base: 0,
        number: 0x000A,
        has_items: false,
        new: None,
        members: &[
            read("CALENDARDATETIME", 0x06F9, V),
            read("CALENDARDATETIMEEND", 0x0705, V),
            property("CARETCATEGORY", 0x0703, V),
            read("CARETNOTEID", 0x05E7, TEXT),
            method("CLOSE", 0x05E6, NOTHING, &[]),
            method("DESELECTALL", 0x0707, NOTHING, &[]),
            read("DOCUMENTS", 0x06FA, object(DOCUMENTCOLLECTION)),
            method(
                "PRINT",
                0x0702,
                NOTHING,
                &[
                    OPT_I, OPT_I, OPT_I, OPT_VAL_V, OPT_I, OPT_TEXT, OPT_VAL_V, OPT_VAL_V,
                    OPT_VAL_V, OPT_TEXT,
                ],
            ),
            method("SELECTDOCUMENT", 0x06FB, NOTHING, &[VAL_V]),
            read("VIEW", 0x06F8, object(VIEW)),
            property("VIEWALIAS", 0x061F, TEXT),
            property("VIEWNAME", 0x061E, TEXT),
        ],
    },
    Class {
        name: "NOTESUISCHEDULER",
        library: Library::Client,
        guid: 0x0A,
        base: 0,
        number: 0x000A,
        has_items: false,
        new: None,
        members: &[
            method(
                "ADDPARTICIPANT",
                0x07B2,
                NOTHING,
                &[TEXT, L, L, OPT_L, OPT_TEXT, OPT_TEXT, OPT_TEXT, OPT_L],
            ),
            property("COLORLEGEND", 0x07AF, V),
            property("DISPLAYALTERNATENAMES", 0x07B4, V),
            property("DISPLAYHOURSPERDAY", 0x07AE, LONG),
            property("DISPLAYMEETINGSUGGESTIONS", 0x07BC, V),
            property("DISPLAYPARTICIPANTSTATUS", 0x07B5, V),
            property("DISPLAYPEOPLE", 0x07B8, V),
            property("DISPLAYRESOURCES", 0x07BA, V),
            property("DISPLAYROOMS", 0x07B9, V),
            property("DISPLAYTWISTIES", 0x07BB, V),
            method("GETPARTICIPANTS", 0x07B1, V, &[L]),
            method("GETSCHEDULEDATA", 0x07B0, NOTHING, &[OPT_L]),
            marked(method("GETSUGGESTIONS", 0x07D7, V, &[])),
            property("INTERVAL", 0x07AD, object(DATERANGE)),
            marked(method("PARTICIPANTTABLECOPY", 0x07BE, V, &[I])),
            marked(method("REFRESH", 0x07C0, NOTHING, &[OPT_VAL_V, OPT_L])),
            method("REMOVEPARTICIPANTS", 0x07B3, V, &[V]),
            property("SCHEDULEGRIDSTART", 0x07BD, object(DATETIME)),
            marked(method(
                "SETPARTICIPANTSFROMITEMS",
                0x07C4,
                NOTHING,
                &[OPT_L],
            )),
            marked(method("SETPARTICIPANTSFROMTABLE", 0x07BF, NOTHING, &[V])),
            property("SETSUGGESTIONRANGE", 0x07D8, LONG),
            property("TIMEZONE", 0x07C1, STRING),
            marked(method(
                "UPDATEPARTICIPANTSFROMITEMS",
                0x07C5,
                NOTHING,
                &[OPT_L],
            )),
            marked(method(
                "UPDATEPARTICIPANTSFROMTABLE",
                0x07C3,
                NOTHING,
                &[V, OPT_L, OPT_L],
            )),
            marked(method("UPDATEPARTICIPANTSTATUS", 0x07C2, NOTHING, &[V])),
        ],
    },
    Class {
        name: "BUTTON",
        library: Library::Design,
        guid: 0x01,
        base: 0,
        number: 0x045A,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "FIELD",
        library: Library::Design,
        guid: 0x03,
        base: 0,
        number: 0x045C,
        has_items: false,
        new: None,
        members: &[],
    },
    Class {
        name: "NAVIGATOR",
        library: Library::Design,
        guid: 0x05,
        base: 0,
        number: 0x045F,
        has_items: false,
        new: None,
        members: &[],
    },
];
