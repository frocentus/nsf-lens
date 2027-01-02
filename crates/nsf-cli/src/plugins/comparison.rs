//! Shows which versions of plugins several places have, such as a Notes client and the
//! database with the update site of a server.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::{described, tags, workspaces, Needs, Plugin, Plugins, Range, Version};

/// A name and a version.
type Id = (String, String);

/// What one place has of a plugin.
struct Found {
    /// The name of the plugin if the row is for a library.
    plugin: String,
    version: String,
    order: Version,
    /// It is there, but Notes does not load it.
    is_off: bool,
    /// Notes brings it along.
    is_shipped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    /// At no place, or not in a version that fits.
    Missing,
    /// The same, but the application also works without it.
    Optional,
    SwitchedOff,
    /// At least one place does not have it, or not in a version that fits.
    NotEverywhere,
    Different,
    Same,
    /// Each Notes has it, and the update sites do not need to.
    PartOfNotes,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Optional => "missing_optional",
            Self::SwitchedOff => "switched_off",
            Self::NotEverywhere => "not_everywhere",
            Self::Different => "different",
            Self::Same => "same",
            Self::PartOfNotes => "part_of_notes",
        }
    }
}

struct Row {
    name: String,
    /// The versions that others need, and who does. Nobody is the application itself.
    needed: Vec<(Range, String)>,
    state: State,
    /// For each place, the newest one first.
    found: Vec<Vec<Found>>,
}

pub struct Comparison {
    places: Vec<PathBuf>,
    libraries: Vec<Row>,
    plugins: Vec<Row>,
}

/// One of the places.
struct Place {
    folder: PathBuf,
    plugins: Plugins,
    off: BTreeSet<Id>,
}

impl Place {
    fn is_shipped(&self, plugin: &Plugin) -> bool {
        let folders = ["framework", "osgi"].map(|name| self.folder.join(name));
        let path = plugin.path();
        path.is_some_and(|path| folders.iter().any(|folder| path.starts_with(folder)))
    }

    fn found(&self, plugin: &Plugin) -> Found {
        let id = (plugin.name.clone(), plugin.version.clone());
        let is_shipped = self.is_shipped(plugin);
        Found {
            is_off: !is_shipped && self.off.contains(&id),
            is_shipped,
            plugin: id.0,
            version: id.1,
            order: plugin.order.clone(),
        }
    }

    fn of_name(&self, name: &str) -> impl Iterator<Item = &Plugin> {
        let same = self.plugins.by_name.get(name).into_iter().flatten();
        same.map(|&at| &self.plugins.list[at])
    }
}

impl Comparison {
    /// Compares what an application needs, or everything.
    pub fn new(places: &[PathBuf], needs: Option<&Needs>) -> Result<Self, String> {
        if places.len() < 2 {
            return Err("a comparison needs at least two places, each with --from".into());
        }
        let read = |folder: &PathBuf| {
            Ok(Place {
                folder: folder.clone(),
                // Together, the same one would only be there once.
                plugins: Plugins::read(std::slice::from_ref(folder))?,
                off: switched_off(folder),
            })
        };
        let places = places
            .iter()
            .map(read)
            .collect::<Result<Vec<_>, String>>()?;
        let names = match needs {
            Some(needs) => all_needed(&places, needs),
            None => {
                let names = places.iter().flat_map(|p| p.plugins.by_name.keys());
                names.map(|name| (name.clone(), Vec::new())).collect()
            }
        };
        let optional = needs.map_or(&[][..], |n| &n.plugins);
        let optional = optional.iter().filter(|p| p.1).map(|p| p.0.as_str());
        let optional: BTreeSet<&str> = optional.collect();
        let plugins = names.into_iter().map(|(name, needed)| {
            let found = places.iter().map(|p| p.of_name(&name).map(|f| p.found(f)));
            let found = found.map(Iterator::collect).collect();
            let is_optional =
                optional.contains(&name[..]) && needed.iter().all(|(_, by)| by.is_empty());
            row(&places, name, needed, found, is_optional)
        });
        let libraries = needs.map_or(&[][..], |n| &n.libraries).iter().map(|id| {
            let found = places.iter().map(|place| {
                let list = place.plugins.list.iter();
                let with_it =
                    list.filter(|p| p.libraries.iter().any(|l| l.id.as_ref() == Some(id)));
                let mut found: Vec<_> = with_it.map(|p| place.found(p)).collect();
                found.sort_by(|a, b| b.order.cmp(&a.order));
                found
            });
            row(&places, id.clone(), Vec::new(), found.collect(), false)
        });
        Ok(Self {
            libraries: libraries.collect(),
            plugins: plugins.collect(),
            places: places.iter().map(|p| p.folder.clone()).collect(),
        })
    }

    /// How much of what the application cannot do without is at none of the places.
    pub fn missing(&self) -> usize {
        let all = self.libraries.iter().chain(&self.plugins);
        all.filter(|r| r.state == State::Missing).count()
    }

    pub fn as_text(&self) -> String {
        let mut text = String::new();
        for (at, place) in self.places.iter().enumerate() {
            text += &format!("[{}] {}\n", at + 1, place.display());
        }
        text += &self.table("libraries for XPages", self.libraries.iter().collect());
        let of = |state: State| self.plugins.iter().filter(move |r| r.state == state);
        for (state, title) in [
            (State::SwitchedOff, "switched off in Notes"),
            (State::NotEverywhere, "not at every place"),
            (State::Different, "different versions"),
        ] {
            text += &self.table(title, of(state).collect());
        }
        for (state, title) in [
            (State::Missing, "at no place"),
            (
                State::Optional,
                "at no place, but optional for the database",
            ),
        ] {
            let mut lines = BTreeSet::new();
            let libraries = self.libraries.iter().filter(|r| r.state == state);
            for row in libraries.chain(of(state)) {
                let newest = row.found.iter().filter_map(|f| f.first());
                let newest = newest.max_by(|a, b| a.order.cmp(&b.order));
                let newest = newest.map(|f| &f.version);
                let mut unmet = row.needed.iter().filter(|n| !row.is_met(&n.0));
                // One is enough, best with the plugin that needs it.
                let first = unmet.clone().find(|n| !n.1.is_empty());
                let first = first.or_else(|| unmet.next());
                let no_one = (Range::default(), String::new());
                let (versions, by) = first.unwrap_or(&no_one);
                let line = match self.libraries.iter().any(|l| std::ptr::eq(l, row)) {
                    true => format!("the XPages library {}", row.name),
                    false => described(&row.name, versions, by, newest),
                };
                lines.insert(line);
            }
            if !lines.is_empty() {
                text += &format!("\n{title}:\n");
            }
            for line in lines {
                text += &format!("  {line}\n");
            }
        }
        text += "\n";
        for (state, title) in [
            (State::Same, "the same at every place"),
            (State::PartOfNotes, "part of Notes"),
        ] {
            text += &format!("{title}: {} plugin(s)\n", of(state).count());
        }
        text
    }

    fn table(&self, title: &str, rows: Vec<&Row>) -> String {
        if rows.is_empty() {
            return String::new();
        }
        let mut lines = vec![vec![format!("{title}:")]];
        lines[0].extend((1..=self.places.len()).map(|n| format!("[{n}]")));
        for row in rows {
            let found = row.found.iter().map(|found| match found.is_empty() {
                true => "-".to_owned(),
                false => {
                    let mut text = found.iter().map(Found::text).collect::<Vec<_>>().join(", ");
                    if !row.fits(found) {
                        text += " (does not fit)";
                    }
                    text
                }
            });
            let name = format!("  {}", row.name);
            lines.push(std::iter::once(name).chain(found).collect());
        }
        let widths = (0..=self.places.len()).map(|at| {
            let width = lines.iter().map(|line| line[at].chars().count());
            width.max().unwrap_or(0)
        });
        let widths: Vec<_> = widths.collect();
        let lines = lines.iter().map(|line| {
            let parts = line.iter().zip(&widths);
            let line: Vec<_> = parts
                .map(|(part, width)| format!("{part:width$}"))
                .collect();
            format!("{}\n", line.join("  ").trim_end())
        });
        format!("\n{}", lines.collect::<String>())
    }

    pub fn as_json(&self) -> Value {
        let found = |f: &Found| {
            json!({
                "plugin": f.plugin,
                "version": f.version,
                "switched_off": f.is_off,
                "part_of_notes": f.is_shipped,
            })
        };
        let found = |row: &Row| {
            let places = row.found.iter();
            let places = places.map(|f| f.iter().map(found).collect::<Vec<_>>());
            places.collect::<Vec<_>>()
        };
        let plugins = self.plugins.iter().map(|row| {
            let needed = row.needed.iter();
            let needed =
                needed.map(|(versions, by)| json!({ "by": by, "versions": versions.text }));
            json!({
                "name": row.name,
                "state": row.state.name(),
                "needed": needed.collect::<Vec<_>>(),
                "places": found(row),
            })
        });
        let libraries = self.libraries.iter();
        let libraries = libraries
            .map(|row| json!({ "id": row.name, "state": row.state.name(), "places": found(row) }));
        let places = self.places.iter().map(|p| p.display().to_string());
        json!({
            "places": places.collect::<Vec<_>>(),
            "libraries": libraries.collect::<Vec<_>>(),
            "plugins": plugins.collect::<Vec<_>>(),
        })
    }
}

impl Found {
    fn text(&self) -> String {
        let off = if self.is_off { " (off)" } else { "" };
        format!("{}{off}", self.version)
    }
}

impl Row {
    /// Whether one place has all the versions that are needed.
    fn fits(&self, found: &[Found]) -> bool {
        let is_met = |versions: &Range| found.iter().any(|f| versions.allows(&f.order));
        !found.is_empty() && self.needed.iter().all(|(versions, _)| is_met(versions))
    }

    fn is_met(&self, versions: &Range) -> bool {
        self.found
            .iter()
            .flatten()
            .any(|f| versions.allows(&f.order))
    }
}

fn row(
    places: &[Place],
    name: String,
    needed: Vec<(Range, String)>,
    found: Vec<Vec<Found>>,
    is_optional: bool,
) -> Row {
    let mut row = Row {
        name,
        needed,
        state: State::Same,
        found,
    };
    let is_there = row.found.iter().any(|f| !f.is_empty());
    let all = || places.iter().zip(&row.found);
    // Without those that are switched off, another one can still be enough.
    let is_off = |found: &Vec<Found>| {
        let is_on = |versions: &Range| {
            let mut on = found.iter().filter(|f| !f.is_off);
            on.any(|f| versions.allows(&f.order))
        };
        let needed = row.needed.iter().map(|n| &n.0);
        found.iter().any(|f| f.is_off)
            && (found.iter().all(|f| f.is_off) || !needed.into_iter().all(is_on))
    };
    let is_notes = |place: &Place| place.plugins.list.iter().any(|p| place.is_shipped(p));
    let is_part = all().all(|(place, found)| match is_notes(place) {
        true => row.fits(found) && found.iter().any(|f| f.is_shipped),
        false => found.is_empty(),
    });
    // What is switched off does not count, even if it is newer.
    let newest = |found: &Vec<Found>| found.iter().find(|f| !f.is_off).map(|f| f.order.clone());
    let newest: BTreeSet<_> = row.found.iter().map(newest).collect();
    row.state = if !is_there || !row.needed.iter().all(|(versions, _)| row.is_met(versions)) {
        match is_optional {
            true => State::Optional,
            false => State::Missing,
        }
    } else if row.found.iter().any(is_off) {
        State::SwitchedOff
    } else if is_part {
        State::PartOfNotes
    } else if !row.found.iter().all(|found| row.fits(found)) {
        State::NotEverywhere
    } else if newest.len() > 1 {
        State::Different
    } else {
        State::Same
    };
    row
}

/// The names of all plugins that have to be there so that the application runs, with the
/// versions that others need.
fn all_needed(places: &[Place], needs: &Needs) -> BTreeMap<String, Vec<(Range, String)>> {
    let all = || places.iter().flat_map(|place| &place.plugins.list);
    let mut exporters: BTreeMap<&str, Vec<(&Version, &Plugin)>> = BTreeMap::new();
    for plugin in all() {
        for export in &plugin.exports {
            let same = exporters.entry(&export.package).or_default();
            same.push((&export.version, plugin));
        }
    }
    let mut needed: BTreeMap<String, Vec<(Range, String)>> = BTreeMap::new();
    let names = needs.plugins.iter().map(|p| p.0.clone());
    let libraries = needs.libraries.iter().filter_map(|id| {
        let with_it = all().filter(|p| p.libraries.iter().any(|l| l.id.as_ref() == Some(id)));
        with_it.max_by(|a, b| a.order.cmp(&b.order))
    });
    let names = names.chain(libraries.map(|p| p.name.clone()));
    let mut open: VecDeque<_> = names
        .map(|name| (name, Range::default(), String::new()))
        .collect();
    let mut packages = VecDeque::new();
    let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
    loop {
        // Packages come last, as a plugin that is needed anyway can have them.
        let Some((name, versions, by)) = open.pop_front() else {
            let Some((import, by)) = packages.pop_front() else {
                return needed;
            };
            let (import, by): (&super::Require, &Plugin) = (import, by);
            let fitting = exporters.get(&import.name[..]).into_iter().flatten();
            let fitting = fitting.filter(|(version, _)| import.versions.allows(version));
            let fitting: Vec<_> = fitting.collect();
            let is_seen = |p: &Plugin| seen.contains(&(&p.name[..], &p.version[..]));
            // If nobody has it, it can be from Java itself.
            if !fitting.iter().any(|(_, plugin)| is_seen(plugin)) {
                let best = fitting
                    .into_iter()
                    .max_by(|a, b| (a.0, &a.1.order).cmp(&(b.0, &b.1.order)));
                open.extend(
                    best.map(|(_, plugin)| {
                        (plugin.name.clone(), Range::default(), by.name.clone())
                    }),
                );
            }
            continue;
        };
        // Another name for the plugin with the base of Eclipse.
        let name = match &name[..] {
            "system.bundle" => "org.eclipse.osgi".to_owned(),
            _ => name,
        };
        let same = needed.entry(name.clone()).or_default();
        let need = (versions.clone(), by);
        if !same.contains(&need) {
            same.push(need);
        }
        let fitting = places.iter().flat_map(|p| p.of_name(&name));
        let fitting = fitting.filter(|p| versions.allows(&p.order));
        let Some(plugin) = fitting.max_by(|a, b| a.order.cmp(&b.order)) else {
            continue;
        };
        if !seen.insert((&plugin.name, &plugin.version)) {
            continue;
        }
        let by = || plugin.name.clone();
        let requires = plugin.requires.iter().filter(|r| !r.is_optional);
        open.extend(requires.map(|r| (r.name.clone(), r.versions.clone(), by())));
        let fragments = places.iter();
        let fragments = fragments.filter_map(|p| p.plugins.fragments.get(&plugin.name));
        let parts = fragments.flatten().chain(&plugin.host);
        open.extend(parts.map(|name| (name.clone(), Range::default(), by())));
        let imports = plugin.imports.iter();
        let imports = imports.filter(|i| !i.is_optional && !i.name.starts_with("java."));
        packages.extend(imports.map(|import| (import, plugin)));
    }
}

/// The plugins that were installed later on, but belong to features that are disabled.
/// Notes lists those that it loads.
fn switched_off(folder: &Path) -> BTreeSet<Id> {
    let mut off = BTreeSet::new();
    for workspace in workspaces(folder) {
        let settings = workspace.join(".config/org.eclipse.update/platform.xml");
        let Ok(settings) = std::fs::read(settings) else {
            continue;
        };
        let Some(listed) = listed_features(&String::from_utf8_lossy(&settings)) else {
            continue;
        };
        let features = std::fs::read_dir(workspace.join("applications/eclipse/features"));
        let features = features.into_iter().flatten().flatten();
        let features = features.filter_map(|entry| {
            let text = std::fs::read(entry.path().join("feature.xml")).ok()?;
            Feature::read(&String::from_utf8_lossy(&text))
        });
        off.extend(off_in(&features.collect::<Vec<_>>(), listed));
    }
    off
}

struct Feature {
    id: Id,
    includes: Vec<Id>,
    plugins: Vec<Id>,
}

impl Feature {
    fn read(text: &str) -> Option<Self> {
        let (mut id, mut includes, mut plugins) = (None, Vec::new(), Vec::new());
        for (name, mut values) in tags(text) {
            let mut value = |name: &str| values.remove(name).unwrap_or_default();
            let own = (value("id"), value("version"));
            match name {
                "feature" => id = Some(own),
                "includes" => includes.push(own),
                "plugin" => plugins.push(own),
                _ => {}
            }
        }
        Some(Self {
            id: id?,
            includes,
            plugins,
        })
    }
}

/// The features that Notes loads from the directory with what was installed later on. None
/// if it does not decide by them.
fn listed_features(settings: &str) -> Option<BTreeSet<Id>> {
    let mut listed = None;
    let mut is_here = false;
    for (name, mut values) in tags(settings) {
        let mut value = |name: &str| values.remove(name).unwrap_or_default();
        match name {
            "site" => {
                let address = value("url");
                is_here = address
                    .trim_end_matches('/')
                    .ends_with("applications/eclipse")
                    && value("policy") == "MANAGED-ONLY";
                if is_here {
                    listed.get_or_insert_with(BTreeSet::new);
                }
            }
            "feature" if is_here => {
                listed.as_mut()?.insert((value("id"), value("version")));
            }
            _ => {}
        }
    }
    listed
}

fn off_in(features: &[Feature], mut on: BTreeSet<Id>) -> BTreeSet<Id> {
    loop {
        let parts = features.iter().filter(|f| on.contains(&f.id));
        let parts: Vec<_> = parts.flat_map(|f| f.includes.clone()).collect();
        let before = on.len();
        on.extend(parts);
        if on.len() == before {
            break;
        }
    }
    let (on, off): (Vec<_>, Vec<_>) = features.iter().partition(|f| on.contains(&f.id));
    let plugins = |list: Vec<&Feature>| -> BTreeSet<Id> {
        list.iter().flat_map(|f| f.plugins.clone()).collect()
    };
    &plugins(off) - &plugins(on)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{jar, zip};
    use super::*;

    #[test]
    fn compares_a_client_with_an_update_site() {
        let exe = std::env::current_exe().unwrap();
        let client = exe.with_file_name(format!("compared-{}", std::process::id()));
        let put = |path: &str, data: &[u8]| {
            let path = client.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        };
        let app = jar(
            "app",
            "2.0.0",
            "Require-Bundle: base,tool;bundle-version=\"[2.0,3.0)\",system.bundle,\r\n  \
             lost,unused;resolution:=optional\r\n\
             Import-Package: api;version=\"[1.0,2.0)\",java.util,org.w3c.dom\r\n",
        );
        let api = jar("api", "5.0.0", "Export-Package: api;version=\"1.5\"\r\n");
        let newer = jar("newer", "9.0.0", "Export-Package: api;version=\"2.0\"\r\n");
        put(
            "framework/shared/eclipse/plugins/a.jar",
            &jar("base", "1.0.0", ""),
        );
        put(
            "framework/rcp/eclipse/plugins/a.jar",
            &jar("org.eclipse.osgi", "3.0.0", ""),
        );
        put(
            "framework/rcp/eclipse/plugins/both.jar",
            &jar("both", "1.0.0", ""),
        );
        let later = "workspace/applications/eclipse";
        put(
            &format!("{later}/plugins/both.jar"),
            &jar("both", "2.0.0", ""),
        );
        put(
            &format!("{later}/plugins/app.jar"),
            &jar("app", "1.0.0", ""),
        );
        put(&format!("{later}/plugins/api.jar"), &api);
        put(
            &format!("{later}/plugins/tool.jar"),
            &jar("tool", "1.0.0", ""),
        );
        let feature = |id: &str, rest: &str| {
            let text = format!("<feature id='{id}' version='1'>{rest}</feature>");
            put(
                &format!("{later}/features/{id}/feature.xml"),
                text.as_bytes(),
            );
        };
        feature("on", "<includes id='part' version='1'/>");
        feature("part", "<plugin id='app' version='1.0.0'/>");
        feature(
            "off",
            "<plugin id='app' version='1.0.0'/><plugin id='api' version='5.0.0'/>\
             <plugin id='both' version='2.0.0'/>",
        );
        put(
            "workspace/.config/org.eclipse.update/platform.xml",
            b"<config><site policy='MANAGED-ONLY' url='platform:/base/'>\
              <feature id='off' version='1'/></site>\
              <site policy='MANAGED-ONLY' url='platform:/config/../applications/eclipse/'>\
              <feature id='on' version='1'/></site></config>",
        );
        put(
            "site.zip",
            &zip(&[
                ("plugins/app.jar", &app),
                ("plugins/api.jar", &api),
                ("plugins/newer.jar", &newer),
                ("plugins/both.jar", &jar("both", "2.0.0", "")),
                ("plugins/tool.jar", &jar("tool", "2.1.0", "")),
            ]),
        );
        let needs = Needs {
            plugins: vec![("app".into(), false), ("extra".into(), true)],
            libraries: vec!["my.library".into()],
        };
        let places = [client.clone(), client.join("site.zip")];
        let compared = Comparison::new(&places, Some(&needs));
        let all = Comparison::new(&places, None);
        let one = Comparison::new(&places[..1], None);
        std::fs::remove_dir_all(&client).unwrap();

        let states = |compared: &Comparison| {
            let rows = compared.plugins.iter();
            let rows = rows.map(|r| (r.name.clone(), r.state));
            rows.collect::<Vec<_>>()
        };
        let compared = compared.unwrap();
        let expected = [
            ("api", State::SwitchedOff),
            ("app", State::Different),
            ("base", State::PartOfNotes),
            ("extra", State::Optional),
            ("lost", State::Missing),
            ("org.eclipse.osgi", State::PartOfNotes),
            ("tool", State::NotEverywhere),
        ];
        assert_eq!(
            states(&compared),
            expected.map(|(name, state)| (name.to_owned(), state))
        );
        assert_eq!(compared.missing(), 2);
        let text = compared.as_text();
        let text = text.split_once("\n\n").unwrap().1;
        assert_eq!(
            text,
            "libraries for XPages:  [1]  [2]
  my.library           -    -

switched off in Notes:  [1]          [2]
  api                   5.0.0 (off)  5.0.0

not at every place:  [1]                   [2]
  tool               1.0.0 (does not fit)  2.1.0

different versions:  [1]    [2]
  app                1.0.0  2.0.0

at no place:
  the XPages library my.library
  the plugin lost, which app needs

at no place, but optional for the database:
  the plugin extra

the same at every place: 0 plugin(s)
part of Notes: 2 plugin(s)
"
        );
        let json = compared.as_json();
        assert_eq!(json["plugins"][0]["state"], "switched_off");
        assert_eq!(json["plugins"][0]["places"][0][0]["switched_off"], true);
        assert_eq!(json["plugins"][6]["needed"][0]["versions"], "[2.0,3.0)");

        let all = all.unwrap();
        assert_eq!(all.missing(), 0);
        assert_eq!(all.plugins.len(), 7);
        // Notes loads its own older one.
        assert!(states(&all).contains(&("both".into(), State::Different)));
        assert!(states(&all).contains(&("newer".into(), State::NotEverywhere)));
        assert!(one.is_err());
    }

    #[test]
    fn only_trusts_lists_that_decide() {
        let site = |policy: &str| {
            format!("<site policy='{policy}' url='file:/C:/x/applications/eclipse/'></site>")
        };
        assert_eq!(listed_features(&site("USER-EXCLUDE")), None);
        assert_eq!(
            listed_features(&site("MANAGED-ONLY")),
            Some(BTreeSet::new())
        );
        assert_eq!(listed_features("<config/>"), None);
    }
}
