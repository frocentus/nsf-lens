//! The words of the language, as Notes 14.5 reads them.

/// Words that cannot be names of variables or procedures.
const RESERVED: &str = " ACCESS ACTIVATEAPP ALIAS AND ANY APPACTIVATE APPEND AS BASE BEEP BINARY BYVAL CALL CASE CHDIR \
CHDRIVE CLOSE CONST DECLARE DEFBOOL DEFBYTE DEFCUR DEFDBL DEFINT DEFLNG DEFSNG DEFSTR DEFVAR DELETE \
DIM DO ELSE ELSEIF END EQV ERASE EVENT EVALUATE EXECUTE EXIT EXPLICIT FILECOPY FOR FORALL FROM \
FUNCTION GET GETFILEATTR GOSUB GOTO IF IMP IN INPUT IS ISA KILL LET LIB LIKE LINE LIST LMBCS LOCK \
LOOP LSET LSSERVER ME MKDIR MOD NAME NEW NEXT NOCASE NOPITCH NOT NOTHING ON OPEN OPTION OR OUTPUT PITCH \
PRESERVE PRINT PRIVATE PROPERTY PUBLIC PUT RANDOM RANDOMIZE READ REDIM REMOVE RESET RESUME RETURN \
RMDIR RSET SEEK SELECT SENDKEYS SET SETATTR SETFILEATTR SHARED SLEEP SPC STATIC STEP STOP SUB TAB THEN TO \
TYPE UNICODE UNLOCK UNTIL USE USELSX WEND WHILE WIDTH WITH WRITE XOR CLASS BOOLEAN BYTE CURRENCY \
DOUBLE INTEGER LONG SINGLE STRING VARIANT DATE ERR TIME ERROR FALSE NULL PI TRUE REM ";

/// Functions of Notes that can also be names of variables.
const SOFT: [&str; 4] = ["ISDEFINED", "CREATEOBJECT", "GETOBJECT", "TEXT"];

pub fn is_reserved(word: &str) -> bool {
    RESERVED.contains(&format!(" {word} ")) || is_function(word) && !SOFT.contains(&word)
}

/// The numbers of arguments that a function can have, and whether it also has a
/// form with `$`. The number `9` stands for any.
const FUNCTIONS: &str = "\
ABS:1 ACOS:1 ARRAYAPPEND:2 ARRAYGETINDEX:23 ARRAYREPLACE:3 ARRAYUNIQUE:12 ASC:1 ASIN:1 ATN:1 ATN2:2 \
BIN$:1 CBOOL:1 CBYTE:1 CCUR:1 CDAT:1 CDBL:1 CHR$:1 CINT:1 CLNG:1 CODELOCK:1 CODELOCKCHECK:1 \
CODEUNLOCK:1 COMMAND$:0 COS:1 CSNG:1 CSTR:1 CURDIR$:01 CURDRIVE$:0 CVAR:1 CVDATE:1 DATATYPE:1 \
DATE$:0 DATENUMBER:3 DATESERIAL:3 DATEVALUE:1 DAY:1 DIR$:012 DOEVENTS:0 ENVIRON$:1 EOF:1 ERR:0 \
ERROR$:01 ERL:0 EVALUATE:12 EXECUTE:1 EXP:1 FILEATTR:2 FILEDATETIME:1 FILELEN:1 FIX:1 FORMAT$:12 \
FRACTION:1 FREEFILE:0 FULLTRIM:1 GETATTR:1 GETFILEATTR:1 GETOBJECT:012 GETTHREADINFO:1 HEX$:1 HOUR:1 \
IMESETMODE:1 IMESTATUS:0 IMPLODE$:12 INPUT$:2 INPUTB$:2 INPUTBOX$:12357 INPUTBP$:2 INSTR:234 \
INSTRB:23 INSTRBP:23 INSTRC:234 INT:1 ISARRAY:1 ISDATE:1 ISDEFINED:1 ISELEMENT:1 ISEMPTY:1 \
ISLIST:1 ISNULL:1 ISNUMERIC:1 ISOBJECT:1 ISSCALAR:1 ISUNKNOWN:1 JOIN:12 LBOUND:12 LCASE$:1 \
LEFT$:2 LEFTB$:2 LEFTBP$:2 LEFTC$:2 LEN:1 LENB:1 LENBP:1 LENC:1 LISTTAG:1 LOC:1 LOF:1 LOG:1 \
LTRIM$:1 MESSAGEBOX:1235 MID$:23 MIDB$:23 MIDBP$:23 MIDC$:23 MINUTE:1 MONTH:1 MSGBOX:1235 NOW:0 \
OCT$:1 REPLACE:3456 RIGHT$:2 RIGHTB$:2 RIGHTBP$:2 RIGHTC$:2 RND:01 ROUND:2 RTRIM$:1 SECOND:1 \
SEEK:1 SGN:1 SHELL:12 SHELLID:12 SIN:1 SLEEP:1 SPACE$:1 SPLIT:1234 SQR:1 STR$:1 STRCOMP:23 STRCOMPARE:23 \
STRCONV:2 STRING$:2 STRLEFT$:234 STRLEFTBACK$:234 STRRIGHT$:234 STRRIGHTBACK$:234 STRTOKEN$:34 \
TAN:1 TIME$:0 TIMENUMBER:3 TIMER:0 TIMESERIAL:3 TIMEVALUE:1 TODAY:0 TRIM$:1 TYPENAME:1 UBOUND:12 \
UCASE$:1 UCHR$:1 USTRING$:2 UNI:1 VAL:1 VARTYPE:1 WEEKDAY:1 YEAR:1 YIELD:0 CREATEOBJECT:1 LSI_INFO:1 \
CREATELOCK:1 DESTROYLOCK:1 BIND:9 ";

/// All functions with the numbers of their arguments.
#[cfg(test)]
pub fn functions() -> impl Iterator<Item = (&'static str, &'static str)> {
    let entries = FUNCTIONS.split_ascii_whitespace();
    let entries = entries.filter_map(|entry| entry.split_once(':'));
    entries.map(|(name, counts)| (name.trim_end_matches('$'), counts))
}

/// The numbers of arguments, or none if there is no such function.
pub fn function(word: &str) -> Option<&'static str> {
    let has_name = |entry: &&str| {
        let name = entry.split(':').next().unwrap_or_default();
        name.trim_end_matches('$') == word
    };
    let entry = FUNCTIONS.split_ascii_whitespace().find(has_name)?;
    entry.split(':').nth(1)
}

pub fn is_function(word: &str) -> bool {
    function(word).is_some()
}

/// Functions that Notes calculates when all their arguments are constants. The
/// value is then a constant, too.
pub fn is_calculated(word: &str) -> bool {
    const CALCULATED: &str = " ABS ACOS ASIN ATN ATN2 BIN COS DATATYPE EXP FIX FRACTION HEX INSTR \
        INSTRB INSTRBP INSTRC INT LCASE LEFT LEFTB LEFTBP LEFTC LEN LENB LENBP LENC LOG LTRIM MID \
        MIDB MIDBP MIDC OCT RIGHT RIGHTB RIGHTBP RIGHTC ROUND RTRIM SGN SIN SQR STR TAN TIMENUMBER \
        TIMESERIAL TRIM TYPENAME UCASE UCHR UNI USTRING VAL VARTYPE ";
    CALCULATED.contains(&format!(" {word} "))
}

pub fn has_text_form(word: &str) -> bool {
    FUNCTIONS.contains(&format!("{word}$:"))
}

/// Functions with a result that can be anything, also an object or an array.
pub fn returns_anything(word: &str) -> bool {
    const ANYTHING: [&str; 17] = [
        "ARRAYAPPEND",
        "ARRAYREPLACE",
        "ARRAYUNIQUE",
        "ARRAYGETINDEX",
        "BIND",
        "CREATEOBJECT",
        "CVAR",
        "EVALUATE",
        "EXECUTE",
        "FULLTRIM",
        "GETOBJECT",
        "GETTHREADINFO",
        "LSI_INFO",
        "SPLIT",
        "REPLACE",
        "STRTOKEN",
        "ABS",
    ];
    ANYTHING.contains(&word)
}

/// Statements that are a word and values: the numbers of values.
pub fn command(word: &str) -> Option<&'static str> {
    Some(match word {
        "ACTIVATEAPP" | "APPACTIVATE" | "CHDIR" | "CHDRIVE" | "EXECUTE" | "IMESETMODE" | "KILL"
        | "MKDIR" | "RMDIR" | "SLEEP" => "1",
        "BEEP" | "DOEVENTS" | "RESET" | "STOP" | "YIELD" => "0",
        "END" | "RANDOMIZE" => "01",
        "ERROR" | "EVALUATE" | "SENDKEYS" => "12",
        "FILECOPY" | "SETATTR" | "SETFILEATTR" => "2",
        "MESSAGEBOX" | "MSGBOX" => "1235",
        _ => return None,
    })
}

/// Classes of Notes, of which only the names are known here.
const CLASSES: [&str; 6] = [
    "BUTTON",
    "FIELD",
    "NAVIGATOR",
    "VIEW",
    "DATABASE",
    "PICTURE",
];

pub fn is_class(word: &str) -> bool {
    CLASSES.contains(&word)
}

/// Classes of which all members are known. Others can have some that are not in
/// any documentation.
const WELL_KNOWN: [&str; 20] = [
    "NOTESSESSION",
    "NOTESDATABASE",
    "NOTESDOCUMENT",
    "NOTESITEM",
    "NOTESVIEW",
    "NOTESDOCUMENTCOLLECTION",
    "NOTESDATETIME",
    "NOTESNAME",
    "NOTESAGENT",
    "NOTESUIWORKSPACE",
    "NOTESUIDATABASE",
    "NOTESUIDOCUMENT",
    "NOTESUIVIEW",
    "JAVASESSION",
    "JAVACLASS",
    "JAVAERROR",
    "JAVAMETHOD",
    "JAVAMETHODCOLLECTION",
    "JAVAPROPERTY",
    "JAVAPROPERTYCOLLECTION",
];

pub fn is_well_known(class: &str) -> bool {
    WELL_KNOWN.contains(&class)
}
