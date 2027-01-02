//! Reads which members the classes of Java have: from archives (`.jar`), and from
//! the file `modules` of a Java virtual machine since Java 9. Only the names and
//! types of the members are read, not their code.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;

use crate::zip::{Archive, Bytes};

/// Larger files are not read.
const MAX_SIZE: usize = 256 << 20;
/// No class is as large as this.
const MAX_CLASS: usize = 16 << 20;
/// No class has as many classes and interfaces above it.
const MOST_BASES: usize = 1000;

const PUBLIC: u16 = 0x0001;
const STATIC: u16 = 0x0008;
const INTERFACE: u16 = 0x0200;
const ABSTRACT: u16 = 0x0400;
/// Made by the compiler, not by a person.
const SYNTHETIC: u16 = 0x1000;

/// A method or field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    /// Such as `(ILjava/lang/String;)V`.
    pub descriptor: String,
    pub is_static: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Class {
    is_public: bool,
    /// Interfaces are abstract, too.
    is_abstract: bool,
    is_interface: bool,
    base: Option<String>,
    interfaces: Vec<String>,
    /// Only those that are public.
    fields: Vec<Member>,
    methods: Vec<Member>,
}

impl Class {
    /// Reads the tables of a class file.
    fn read(data: &[u8]) -> Option<Self> {
        let mut bytes = Bytes::new(data, 0, false);
        if bytes.u32()? != 0xCAFE_BABE {
            return None;
        }
        bytes.take(4)?;
        let constants = Constants::read(&mut bytes)?;
        let access = bytes.u16()?;
        bytes.take(2)?;
        let base = constants.name(bytes.u16()?);
        let count = bytes.u16()?;
        let interfaces: Option<Vec<_>> = (0..count).map(|_| bytes.u16()).collect();
        let interfaces = interfaces?.into_iter().filter_map(|i| constants.name(i));
        Some(Self {
            is_public: access & PUBLIC != 0,
            is_abstract: access & ABSTRACT != 0,
            is_interface: access & INTERFACE != 0,
            base,
            interfaces: interfaces.collect(),
            fields: members(&mut bytes, &constants)?,
            methods: members(&mut bytes, &constants)?,
        })
    }
}

#[derive(Default)]
struct Constants<'a> {
    texts: HashMap<u16, Cow<'a, str>>,
    /// The texts with the names of classes and packages, and those of values.
    names: HashMap<u16, u16>,
}

impl<'a> Constants<'a> {
    fn read(bytes: &mut Bytes<'a>) -> Option<Self> {
        let mut constants = Self::default();
        let count = bytes.u16()?;
        let mut index = 1;
        while index < count {
            let kind = bytes.u8()?;
            match kind {
                1 => {
                    let length = bytes.u16()?.into();
                    let text = String::from_utf8_lossy(bytes.take(length)?);
                    constants.texts.insert(index, text);
                }
                7 | 8 | 19 | 20 => {
                    constants.names.insert(index, bytes.u16()?);
                }
                16 => {
                    bytes.take(2)?;
                }
                15 => {
                    bytes.take(3)?;
                }
                3 | 4 | 9..=12 | 17 | 18 => {
                    bytes.take(4)?;
                }
                // These two count as two constants.
                5 | 6 => {
                    bytes.take(8)?;
                    index += 1;
                }
                _ => return None,
            }
            index += 1;
        }
        Some(constants)
    }

    fn name(&self, index: u16) -> Option<String> {
        let text = self.texts.get(self.names.get(&index)?)?;
        Some(text.to_string())
    }
}

fn members(bytes: &mut Bytes, constants: &Constants<'_>) -> Option<Vec<Member>> {
    let mut members = Vec::new();
    for _ in 0..bytes.u16()? {
        let access = bytes.u16()?;
        let name = constants.texts.get(&bytes.u16()?)?;
        let descriptor = constants.texts.get(&bytes.u16()?)?;
        for _ in 0..bytes.u16()? {
            // The code is in here, too.
            bytes.take(2)?;
            let length = bytes.size()?;
            bytes.take(length)?;
        }
        if access & PUBLIC != 0 && access & SYNTHETIC == 0 {
            members.push(Member {
                name: name.to_string(),
                descriptor: descriptor.to_string(),
                is_static: access & STATIC != 0,
            });
        }
    }
    Some(members)
}

/// The text that a method without parameters always returns, if its code is nothing
/// but `return "text";`.
pub fn constant_result(class: &[u8], method: &str) -> Option<String> {
    let mut bytes = Bytes::new(class, 0, false);
    bytes.take(8)?;
    let constants = Constants::read(&mut bytes)?;
    bytes.take(6)?;
    let count = bytes.u16()?;
    bytes.take(usize::from(count) * 2)?;
    for is_method in [false, true] {
        for _ in 0..bytes.u16()? {
            bytes.take(2)?;
            let name = constants.texts.get(&bytes.u16()?)?;
            let is_it = is_method && name == method;
            bytes.take(2)?;
            for _ in 0..bytes.u16()? {
                let kind = constants.texts.get(&bytes.u16()?)?;
                let length = bytes.size()?;
                let data = bytes.take(length)?;
                if !is_it || kind != "Code" {
                    continue;
                }
                // Behind the sizes of the stack, the variables and the code.
                let index = match data.get(8..)? {
                    [0x12, index, 0xB0, ..] => u16::from(*index),
                    [0x13, high, low, 0xB0, ..] => u16::from_be_bytes([*high, *low]),
                    _ => return None,
                };
                return constants.name(index);
            }
        }
    }
    None
}

/// Whether other classes could use the class by its name. Anonymous classes
/// have a number.
fn is_nameable(name: &str) -> bool {
    let last = name.rsplit('/').next().unwrap_or(name);
    last != "module-info"
        && last != "package-info"
        && !last
            .split('$')
            .skip(1)
            .any(|part| part.starts_with(|c: char| c.is_ascii_digit()))
}

/// Something with class files. Names of classes are like `java/util/List`.
trait Container {
    fn names(&self) -> Vec<String>;
    fn read(&self, name: &str) -> Option<Vec<u8>>;
}

/// The class files in a file `.jar`.
struct Jar {
    archive: Archive,
    names: Vec<String>,
}

impl Jar {
    fn new(archive: Archive) -> Self {
        let classes = archive.names().filter_map(|n| n.strip_suffix(".class"));
        // Versions of a class for newer machines are not looked at.
        let classes = classes.filter(|c| !c.starts_with("META-INF/") && is_nameable(c));
        let names = classes.map(str::to_owned).collect();
        Self { archive, names }
    }
}

impl Container for Jar {
    fn names(&self) -> Vec<String> {
        self.names.clone()
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.archive.read(&format!("{name}.class"), MAX_CLASS)
    }
}

impl Container for HashMap<String, Vec<u8>> {
    fn names(&self) -> Vec<String> {
        self.keys().cloned().collect()
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.get(name).cloned()
    }
}

/// Classes from one file.
pub struct ClassFiles {
    container: Box<dyn Container>,
    known: RefCell<HashMap<String, Option<Rc<Class>>>>,
    public: OnceCell<Vec<String>>,
}

impl ClassFiles {
    /// The classes in a file `.jar`.
    pub fn of_archive(data: Vec<u8>) -> Option<Self> {
        Some(Self::new(Box::new(Jar::new(Archive::of_bytes(data)?))))
    }

    /// The same for a file on the disk, which is not read at once.
    pub fn of_file(path: &Path) -> Option<Self> {
        Some(Self::new(Box::new(Jar::new(Archive::of_file(path)?))))
    }

    /// Compiled classes with their names, such as `org/example/Demo`.
    pub fn of_list(classes: HashMap<String, Vec<u8>>) -> Self {
        Self::new(Box::new(classes))
    }

    /// The classes of the Java virtual machine in a directory, such as `jvm` in
    /// the program folder of Notes.
    pub fn of_machine(directory: &Path) -> Option<Self> {
        let modules = Modules::open(&directory.join("lib/modules"))?;
        Some(Self::new(Box::new(modules)))
    }

    fn new(container: Box<dyn Container>) -> Self {
        Self {
            container,
            known: RefCell::default(),
            public: OnceCell::new(),
        }
    }

    fn class(&self, name: &str) -> Option<Rc<Class>> {
        if let Some(known) = self.known.borrow().get(name) {
            return known.clone();
        }
        let class = self.container.read(name).and_then(|d| Class::read(&d));
        let class = class.map(Rc::new);
        let mut known = self.known.borrow_mut();
        known.insert(name.to_owned(), class.clone());
        class
    }

    /// The names of the public classes in alphabetical order.
    fn public(&self) -> &[String] {
        self.public.get_or_init(|| {
            let is_public = |name: &String| {
                let data = self.container.read(name);
                data.and_then(|d| Class::read(&d))
                    .is_some_and(|c| c.is_public)
            };
            let mut names = self.container.names();
            names.retain(is_public);
            names.sort();
            names
        })
    }
}

/// The classes that a script can use.
#[derive(Default)]
pub struct JavaClasses {
    /// From script libraries. Those of the first files count.
    pub own: Vec<Rc<ClassFiles>>,
    /// From the Java virtual machine.
    pub machine: Option<Rc<ClassFiles>>,
}

impl JavaClasses {
    /// The names of the public classes, such as `java/util/List`, and whether
    /// each is from a script library.
    pub fn names(&self) -> Vec<(&str, bool)> {
        let mut known = HashSet::new();
        let own = self.own.iter().map(|f| (f, true));
        let files = own.chain(self.machine.iter().map(|f| (f, false)));
        let names = files.flat_map(|(f, own)| f.public().iter().map(move |n| (n.as_str(), own)));
        names.filter(|(name, _)| known.insert(*name)).collect()
    }

    fn class(&self, name: &str) -> Option<Rc<Class>> {
        let mut files = self.own.iter().chain(&self.machine);
        files.find_map(|files| files.class(name))
    }

    /// The constructors of a class, unless it is abstract.
    pub fn constructors(&self, class: &str) -> Vec<Member> {
        let class = self.class(class).filter(|c| !c.is_abstract);
        let methods = class.iter().flat_map(|c| &c.methods);
        methods.filter(|m| m.name == "<init>").cloned().collect()
    }

    /// The public methods of a class, also those that it inherits. Classes
    /// that are not found are left out. An object does not have the static
    /// methods of its interfaces, but those of `java/lang/Object`, which Notes
    /// does not find in an interface itself.
    pub fn methods(&self, class: &str, of_object: bool) -> Vec<Member> {
        let mut known = HashSet::new();
        let mut found = Vec::new();
        self.visit(class, of_object, &mut |place, class| {
            for method in &class.methods {
                let end = method.descriptor.find(')').unwrap_or_default();
                // The result can be a more special one in the class.
                let key = (method.name.clone(), method.descriptor[..end].to_owned());
                let is_there =
                    place == 0 && !of_object || !(class.is_interface && method.is_static);
                if !method.name.starts_with('<') && is_there && known.insert(key) {
                    found.push(method.clone());
                }
            }
        });
        found
    }

    /// Whether the properties of an object are only those with a method such as `getName`.
    /// Maps, lists, and classes of XPages can have others, and so can unknown classes.
    pub fn has_only_getters(&self, class: &str) -> bool {
        const PLAIN: [&str; 5] = [
            "java/lang/Object",
            "java/lang/Comparable",
            "java/lang/Cloneable",
            "java/lang/Enum",
            "java/io/Serializable",
        ];
        const OTHERS: [&str; 5] = ["java/", "javax/", "jakarta/", "com/ibm/", "lotus/"];
        let mut waiting = vec![class.to_owned()];
        let mut done = HashSet::new();
        while let Some(name) = waiting.pop() {
            if PLAIN.contains(&name.as_str()) || !done.insert(name.clone()) {
                continue;
            }
            let is_other = OTHERS.iter().any(|o| name.starts_with(o));
            let class = self.class(&name).filter(|_| !is_other);
            let Some(class) = class.filter(|_| done.len() <= MOST_BASES) else {
                return false;
            };
            waiting.extend(class.base.iter().chain(&class.interfaces).cloned());
        }
        true
    }

    /// The public fields of a class, also those that it inherits. Notes cannot
    /// read those of a class that is not public.
    pub fn fields(&self, class: &str) -> Vec<Member> {
        let mut known = HashSet::new();
        let mut found = Vec::new();
        self.visit(class, false, &mut |_, class| {
            let fields = class.fields.iter().filter(|_| class.is_public);
            found.extend(fields.filter(|f| known.insert(f.name.clone())).cloned());
        });
        found
    }

    /// Calls something with a class, then with those that it extends. The number
    /// is 0 for the class itself.
    fn visit(&self, class: &str, of_object: bool, each: &mut impl FnMut(usize, &Class)) {
        let mut waiting = vec![class.to_owned()];
        let mut interfaces = Vec::new();
        let mut done = HashSet::new();
        let mut count = 0;
        // Classes come before interfaces, whose methods they define.
        while let Some(name) = waiting.pop().or_else(|| interfaces.pop()) {
            if count > MOST_BASES {
                return;
            }
            if !done.insert(name.clone()) {
                continue;
            }
            let Some(class) = self.class(&name) else {
                continue;
            };
            each(count, &class);
            count += 1;
            if of_object || !class.is_interface {
                waiting.extend(class.base.clone());
            }
            interfaces.extend(class.interfaces.iter().rev().cloned());
        }
    }
}

/// The types of the parameters and of the result in a descriptor.
pub fn types_of(descriptor: &str) -> Option<(Vec<&str>, &str)> {
    let (inside, result) = descriptor.strip_prefix('(')?.split_once(')')?;
    let mut types = Vec::new();
    let mut rest = inside;
    while !rest.is_empty() {
        let name = rest.trim_start_matches('[');
        let length = match name.chars().next()? {
            'L' => name.find(';')? + 1,
            other => other.len_utf8(),
        };
        let (first, after) = rest.split_at(rest.len() - name.len() + length);
        types.push(first);
        rest = after;
    }
    Some((types, result))
}

/// A type as in the source, without its package, such as `Map.Entry[]`.
pub fn readable(descriptor: &str) -> String {
    let name = descriptor.trim_start_matches('[');
    let class = name.strip_prefix('L').and_then(|n| n.strip_suffix(';'));
    let short = match (class, name) {
        (Some(class), _) => class.rsplit('/').next().unwrap_or(class).replace('$', "."),
        (_, "B") => "byte".into(),
        (_, "C") => "char".into(),
        (_, "D") => "double".into(),
        (_, "F") => "float".into(),
        (_, "I") => "int".into(),
        (_, "J") => "long".into(),
        (_, "S") => "short".into(),
        (_, "Z") => "boolean".into(),
        (_, "V") => "void".into(),
        _ => name.to_owned(),
    };
    short + &"[]".repeat(descriptor.len() - name.len())
}

/// The file `lib/modules` of a Java virtual machine, in the format *jimage* of
/// OpenJDK. It is large, so only its lists are kept.
struct Modules {
    file: RefCell<File>,
    /// Where the class files are, and how long.
    classes: HashMap<String, (u64, usize)>,
}

impl Modules {
    fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let mut head = [0; 28];
        file.read_exact(&mut head).ok()?;
        let is_little = head.starts_with(&0xCAFE_DADA_u32.to_le_bytes());
        let mut bytes = Bytes::new(&head, 0, is_little);
        // The version is 1.0.
        if bytes.u32()? != 0xCAFE_DADA || bytes.u32()? != 0x0001_0000 {
            return None;
        }
        bytes.take(8)?;
        let (count, places, texts) = (bytes.size()?, bytes.size()?, bytes.size()?);
        let size = count.checked_mul(8)?.checked_add(places)?;
        let size = size.checked_add(texts)?;
        if size > MAX_SIZE {
            return None;
        }
        let mut lists = vec![0; size];
        file.read_exact(&mut lists).ok()?;
        let begin = 28 + size as u64;
        let (tables, texts) = lists.split_at(count * 8 + places);
        let (offsets, places) = tables.split_at(count * 8);
        let mut offsets = Bytes::new(offsets, count * 4, is_little);

        let mut classes = Vec::new();
        let mut descriptions = Vec::new();
        for _ in 0..count {
            let [module, parent, base, extension, offset, packed, size] =
                attributes(places.get(offsets.size()?..)?)?;
            if text(texts, extension)? != "class" || packed != 0 {
                continue;
            }
            let (module, base) = (text(texts, module)?, text(texts, base)?);
            let place = (begin + offset, usize::try_from(size).ok()?);
            if base == "module-info" {
                descriptions.push((module, place));
                continue;
            }
            let package = text(texts, parent)?;
            if is_nameable(base) {
                classes.push((module, package, base, place));
            }
        }
        let mut modules = Self {
            file: RefCell::new(file),
            classes: HashMap::new(),
        };
        let mut packages = HashSet::new();
        for (module, place) in descriptions {
            let data = modules.read_at(place)?;
            packages.extend(exports(&data)?.into_iter().map(|p| (module, p)));
        }
        for (module, package, base, place) in classes {
            if packages.contains(&(module, package.to_owned())) {
                let name = format!("{package}/{base}");
                modules.classes.insert(name, place);
            }
        }
        Some(modules)
    }

    fn read_at(&self, (offset, size): (u64, usize)) -> Option<Vec<u8>> {
        if size > MAX_CLASS {
            return None;
        }
        let mut data = vec![0; size];
        let mut file = self.file.borrow_mut();
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut data).ok()?;
        Some(data)
    }
}

impl Container for Modules {
    fn names(&self) -> Vec<String> {
        // Reading in the order of the file is faster.
        let mut names: Vec<_> = self.classes.iter().collect();
        names.sort_by_key(|(_, place)| **place);
        names.into_iter().map(|(name, _)| name.clone()).collect()
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.read_at(*self.classes.get(name)?)
    }
}

/// The attributes of a place in `modules`: the names of the module, the folder,
/// the file and its extension, then where it is, and its packed and full size.
fn attributes(data: &[u8]) -> Option<[u64; 7]> {
    let mut found = [0; 7];
    let mut at = 0;
    loop {
        let byte = *data.get(at)?;
        let (kind, length) = (usize::from(byte >> 3), usize::from(byte & 7) + 1);
        if kind == 0 {
            return Some(found);
        }
        let value = data.get(at + 1..at + 1 + length)?;
        let value = value.iter().fold(0, |v, b| v << 8 | u64::from(*b));
        *found.get_mut(kind - 1)? = value;
        at += 1 + length;
    }
}

fn text(texts: &[u8], at: u64) -> Option<&str> {
    let text = texts.get(usize::try_from(at).ok()?..)?;
    let end = text.iter().position(|b| *b == 0)?;
    std::str::from_utf8(&text[..end]).ok()
}

/// The packages that a module offers to all others, from its `module-info`.
fn exports(data: &[u8]) -> Option<Vec<String>> {
    let mut bytes = Bytes::new(data, 8, false);
    let constants = Constants::read(&mut bytes)?;
    // It has no interfaces, fields and methods.
    bytes.take(12)?;
    for _ in 0..bytes.u16()? {
        let name = constants.texts.get(&bytes.u16()?)?;
        let length = bytes.size()?;
        let mut value = Bytes::new(bytes.take(length)?, 0, false);
        if name != "Module" {
            continue;
        }
        value.take(6)?;
        let count = usize::from(value.u16()?);
        value.take(count * 6)?;
        let mut packages = Vec::new();
        for _ in 0..value.u16()? {
            let package = value.u16()?;
            value.take(2)?;
            let friends = usize::from(value.u16()?);
            value.take(friends * 2)?;
            if friends == 0 {
                packages.push(constants.name(package)?);
            }
        }
        return Some(packages);
    }
    Some(Vec::new())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Made with the compiler of Notes from these classes:
    ///
    /// ```java
    /// interface Named { String name(); static int count() { return 0; } }
    /// class Base implements Named {
    ///   public int hidden = 1;
    ///   public String name() { return "base"; }
    ///   protected void secret() { }
    ///   public Object self() { return this; }
    /// }
    /// public class Shape extends Base {
    ///   public static final int CORNERS = 4;
    ///   public int width;
    ///   public Shape next;
    ///   private int own;
    ///   public Shape() { this(1); }
    ///   public Shape(int width) { this.width = width; }
    ///   public int area(int height) { return width * height; }
    ///   public int area() { return area(1); }
    ///   public Shape self() { return this; }
    ///   public static Shape of(String text, long[] sizes, Map.Entry entry, Shape[][] more) {
    ///     return new Shape();
    ///   }
    ///   public Runnable runner() { return new Runnable() { public void run() { own++; } }; }
    ///   public static class Corner { public double x; }
    /// }
    /// ```
    pub const SHAPES: &[u8] = include_bytes!("java_classes/shapes.jar");

    fn shapes() -> JavaClasses {
        let files = ClassFiles::of_archive(SHAPES.to_vec()).unwrap();
        JavaClasses {
            own: vec![Rc::new(files)],
            machine: None,
        }
    }

    fn shown(members: &[Member]) -> Vec<String> {
        let show = |m: &Member| {
            let word = if m.is_static { "static " } else { "" };
            format!("{word}{}{}", m.name, m.descriptor)
        };
        let mut shown: Vec<_> = members.iter().map(show).collect();
        shown.sort();
        shown
    }

    const OF: &str = "static of(Ljava/lang/String;[JLjava/util/Map$Entry;[[LShape;)LShape;";

    #[test]
    fn reads_an_archive() {
        let classes = shapes();
        assert_eq!(classes.names(), [("Shape", true), ("Shape$Corner", true)]);
        let own = [
            "area()I",
            "area(I)I",
            "name()Ljava/lang/String;",
            "runner()Ljava/lang/Runnable;",
            "self()LShape;",
            OF,
        ];
        assert_eq!(shown(&classes.methods("Shape", true)), own);
        assert_eq!(shown(&classes.methods("Shape", false)), own);
        // Notes cannot read the field of the other class.
        assert_eq!(
            shown(&classes.fields("Shape")),
            ["nextLShape;", "static CORNERSI", "widthI"]
        );
        assert_eq!(
            shown(&classes.constructors("Shape")),
            ["<init>()V", "<init>(I)V"]
        );
        let named = "name()Ljava/lang/String;";
        assert_eq!(shown(&classes.methods("Named", true)), [named]);
        assert_eq!(
            shown(&classes.methods("Named", false)),
            [named, "static count()I"]
        );
        assert_eq!(classes.constructors("Named"), []);
        assert_eq!(classes.methods("Missing", true), []);
    }

    #[test]
    fn damaged_archives_do_no_harm() {
        assert!(ClassFiles::of_archive(Vec::new()).is_none());
        for at in 0..SHAPES.len() {
            for value in [1, 0x54] {
                let mut data = SHAPES.to_vec();
                data[at] ^= value;
                let Some(files) = ClassFiles::of_archive(data) else {
                    continue;
                };
                let classes = JavaClasses {
                    own: vec![Rc::new(files)],
                    machine: None,
                };
                for (name, _) in classes.names() {
                    classes.methods(name, true);
                    classes.fields(name);
                }
            }
            ClassFiles::of_archive(SHAPES[..at].to_vec());
        }
    }

    #[test]
    fn shows_types_as_in_the_source() {
        let (types, result) = types_of(&OF[9..]).unwrap();
        let types: Vec<_> = types.into_iter().map(readable).collect();
        assert_eq!(types, ["String", "long[]", "Map.Entry", "Shape[][]"]);
        assert_eq!(readable(result), "Shape");
        assert_eq!(types_of("()V"), Some((vec![], "V")));
        assert_eq!(types_of("(Ljava/lang/String)V"), None);
        assert_eq!(types_of("([)V"), None);
        assert_eq!(types_of("I"), None);
    }

    /// A file `modules` with some files: module, folder, name, ending, contents.
    pub fn modules(files: &[(&str, &str, &str, &str, &[u8])]) -> Vec<u8> {
        fn add(texts: &mut Vec<u8>, text: &str) -> usize {
            let at = texts.len();
            texts.extend(text.bytes().chain([0]));
            at
        }
        let mut texts = vec![0];
        let (mut places, mut offsets, mut all) = (vec![0], Vec::new(), Vec::new());
        for (module, folder, name, ending, data) in files {
            offsets.extend((places.len() as u32).to_le_bytes());
            let names = [module, folder, name, ending].map(|text| add(&mut texts, text));
            let values = names.into_iter().chain([all.len(), 0, data.len()]);
            for (kind, value) in values.enumerate().filter(|(_, v)| *v != 0) {
                places.push((kind as u8 + 1) << 3 | 1);
                places.extend((value as u16).to_be_bytes());
            }
            places.push(0);
            all.extend_from_slice(data);
        }
        let count = files.len();
        let head = [0xCAFE_DADA, 0x1_0000, 0, count, count];
        let head = head.into_iter().chain([places.len(), texts.len()]);
        let mut out: Vec<u8> = head.flat_map(|n| (n as u32).to_le_bytes()).collect();
        out.extend(vec![0; count * 4]);
        [out, offsets, places, texts, all].concat()
    }

    /// A `module-info` that exports the package `open`, and `half` to a friend.
    pub fn module_info() -> Vec<u8> {
        let mut out = b"\xCA\xFE\xBA\xBE\0\0\0\x41\0\x08".to_vec();
        for text in ["Module", "open", "half", "friend"] {
            out.extend([1, 0, text.len() as u8]);
            out.extend(text.bytes());
        }
        out.extend(b"\x14\0\x02\x14\0\x03\x13\0\x04");
        // Nothing but one attribute.
        out.extend([0; 12]);
        out.extend([0, 1, 0, 1, 0, 0, 0, 28]);
        out.extend([0, 7, 0, 0, 0, 0, 0, 0]);
        out.extend([0, 2, 0, 5, 0, 0, 0, 0, 0, 6, 0, 0, 0, 1, 0, 7]);
        out.extend([0; 6]);
        let at = out.len() - 34;
        out[at + 3] = 30;
        out
    }

    /// The class `Shape$Corner`.
    pub fn corner() -> Vec<u8> {
        let archive = Archive::of_bytes(SHAPES.to_vec()).unwrap();
        archive.read("Shape$Corner.class", MAX_CLASS).unwrap()
    }

    #[test]
    fn reads_the_classes_of_a_machine() {
        let (info, class) = (module_info(), corner());
        let data = modules(&[
            ("m", "open", "Corner", "class", &class),
            ("m", "half", "Corner", "class", &class),
            ("m", "closed", "Corner", "class", &class),
            ("m", "open", "Corner$1", "class", &class),
            ("m", "", "module-info", "class", &info),
            ("m", "open", "notes", "txt", b"text"),
        ]);
        let exe = std::env::current_exe().unwrap();
        let folder = exe.with_file_name(format!("nsf-lens-machine-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("lib")).unwrap();
        let read = |data: &[u8]| {
            std::fs::write(folder.join("lib/modules"), data).unwrap();
            let machine = ClassFiles::of_machine(&folder)?;
            let classes = JavaClasses {
                own: Vec::new(),
                machine: Some(Rc::new(machine)),
            };
            let names = classes
                .names()
                .into_iter()
                .map(|(n, own)| (n.to_owned(), own));
            Some((names.collect::<Vec<_>>(), classes.fields("open/Corner")))
        };
        let (names, fields) = read(&data).unwrap();
        assert_eq!(names, [("open/Corner".to_owned(), false)]);
        assert_eq!(shown(&fields), ["xD"]);
        // No damage leads to a crash.
        for at in 0..data.len() - class.len() * 4 {
            let mut data = data.clone();
            data[at] ^= 0x55;
            read(&data);
        }
        read(&data[..60]);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(ClassFiles::of_machine(&folder).is_none());
    }
}
