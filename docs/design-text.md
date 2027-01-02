# Text format of the design

`nsf-lens design` and the extension for Visual Studio Code show design elements as text files. This page describes these files:
what is in them, what can be edited, and [what is missing](#what-the-text-does-not-contain). How to write them back is on
the [usage page](usage.md#write-edited-design-files).

- [Overview](#overview)
- [Structure of a file](#structure-of-a-file)
- [Forms, subforms, pages and shared fields](#forms-subforms-pages-and-shared-fields)
- [Views, folders and shared columns](#views-folders-and-shared-columns)
- [Actions](#actions)
- [Framesets](#framesets)
- [Outlines](#outlines)
- [Contents of frames and entries](#contents-of-frames-and-entries)
- [Agents](#agents)
- [Database properties](#database-properties)
- [Shared actions, help documents and the database script](#shared-actions-help-documents-and-the-database-script)
- [What the text does not contain](#what-the-text-does-not-contain)

## Overview

The text shows what an element says and does: texts, fields, columns, formulas and scripts. It is **not a complete copy** of the element, as
DXL is. When a file is written back, only what was edited changes in the database; everything that the text
does not show stays as it is. What the text does show is removed if its lines are missing. Texts of an
older version of the program can lack such lines, so they are [refused](usage.md#write-edited-design-files) if the text of an element is another one now.

| Element | File | Can be edited | Can be created |
|---|---|---|---|
| Form, subform | `.txt` | names and access, properties, text, fields, actions, formulas, scripts | yes |
| Page | `.txt` | names, properties, text, actions, formulas, scripts | yes |
| Shared field | `.txt` | type, properties, formulas, scripts | yes |
| View, folder | `.txt` | names and access, options, calendar, columns, selection, actions, formulas, scripts | yes |
| Shared column | `.txt` | the column | yes |
| Shared actions | `.txt` | their properties, formulas, scripts | no |
| Frameset | `.txt` | the frames, their properties, formulas | yes |
| Outline | `.txt` | the entries, their properties, formulas | yes |
| Help documents "About" and "Using" | `.txt` | properties, text, formulas, scripts | if there are none yet |
| Agent with a formula or LotusScript | `.formula` or `.lss`, and `.txt` | the code; what starts it, conditions, rights | yes |
| Agent with simple actions | `.txt` | what starts it, conditions, rights, actions | yes |
| Script library | `.lss`, `.js`, `.jss` | all | yes |
| Database properties | `.txt` | all | if there are none yet |
| Database script | `.lss`, and `.txt` for formulas | all | if there is none yet |
| Image, style sheet, theme, other file | the file itself | all | yes |
| XPage, custom control, Java file | the file itself | all | no |
| Java agent | its files, and `.txt` | what starts it, conditions, rights | no |
| Java library, applet | their files | nothing | no |

## Structure of a file

```text
title: Order
alias: order
comment: For the sales team

---- form ----
type: document
background: white

---- text ----
Subject: [Subject]
Total: [Total]

---- fields ----
Subject: text, editable
Total: number, computed
    description: Sum of all lines

---- field Total, default value (formula) ----
@Sum(Amounts)

---- LotusScript ----
Sub Queryopen(Source As Notesuidocument, Mode As Integer, Isnewdoc As Variant, Continue As Variant)
End Sub
```

- The file is UTF-8. It begins with [the names, the comment, the language, the access and the protection](#the-first-lines) of the element.
- **Sections** begin with a heading between `----`. Sections without contents are left out. The order is always the same: `view`, `calendar`, `form` (or `subform`, `page`), `styles`, `columns`, `frames`,
  `entries`, `agent`, `search`, `simple actions`, `text`, `fields`, `buttons`, `images`, `embedded elements`, `hotspots`, `sections`, `tables`, `actions`, then one section for each formula and script, in the order in which they are stored.
- The heading of a code is `<place>, <event> (<language>)`. Without a place, it belongs to the element itself. The same heading can
  be there several times, for example if an image in a hotspot has a script, too; the order tells them apart.
- The languages are `formula`, `LotusScript`, `JavaScript`, `server JavaScript` and `simple actions`. Versions up to 0.5.0 had a section `simple action` for each of them; export such a design again before you edit it.
- Formulas are the source text that Notes shows, with numbers and dates as in the USA: `1.5`, `[12/24/2026]`.
- LotusScript is shown as in the designer. The declarations that Designer adds to it are left out.
- `index.json` lists the elements with more information: IDs, flags, what starts an agent, and `problems` for what could not be read.

### The first lines

```text
title: Order
alias: order
comment: For the sales team
language: en
who may create documents: [Sales]
who may read documents: [Sales]
who may read documents: Jane Doe/Acme
protected from refresh: yes
```

| Line | Meaning | Elements |
|---|---|---|
| `title` | the name; always there | all. That of shared fields, shared actions, help documents and the database script cannot be changed |
| `alias` | another name; one line for each | all but these |
| `comment` | what Designer shows in its lists | all but shared actions, help documents and the database script |
| `language` | the language that the element is for: a code such as `de` or `de-AT`. Without the line, it has none. [Elements in several languages](usage.md#elements-in-several-languages) can have the same name | all |
| `who may create documents` | a user, group, server or role; one line for each. Without a line, everybody | forms |
| `who may read documents` | the same for the documents that are created with the form from then on | forms |
| `who may use it` | the same for the element | views, folders, agents |
| `protected from refresh` | `yes`, `no`: a refresh or replacement of the design leaves the element alone. It is there if it is not the usual value: `no`, but `yes` for help documents | all |
| `passes protection on` | `yes`: copies in other databases are protected as well | all |
| `inherits from template` | the element comes from the template with this name, and not from that of the database | all |

These elements are those with a `.txt` file. [What to know before changing the lines](usage.md#names-access-and-protection) is on the usage page.

## Forms, subforms, pages and shared fields

### The section `form`, `subform` or `page`

What Designer has in the properties of the element, in front of all other sections:

```text
---- form ----
type: response
background: #fff8dc
inherit values: yes
inherit document: rich text in Body
conflicts: merge
```

`type` and `background` are always there, and `insert dialog` in subforms. Another option that is not there has its usual value. The
[usage page](usage.md#properties-of-forms) lists all of them.

### The section `styles`

The fonts, paragraph styles and [looks of cells](#the-section-tables) of the text, each with a name, in front of the section `text`:

```text
---- styles ----
font default: Arial 10
font title: Georgia 22, bold, #1f4e79
font label: Arial 10, bold, dark blue
paragraph default: tabs 6cm
paragraph middle: centered, space after 2

---- text ----
{middle}{title}Order
{label}Customer:	{default}[Customer]
[Remarks]
```

- `{title}` gives the text and the fields after it this font, up to the next mark or the end of the line. A line without a mark has the font
  `default`.
- `{middle}` at the beginning of a line gives the paragraph this style. Without it, the paragraph has the style `default`.
- In the text, `{{title}` stands for `{title}` itself. Other braces are normal text.
- Notes stores no names for fonts. The program calls the most frequent ones `default` and the others `f1`, `p2` and so on. The number of a
  paragraph style is that in Notes. Own names and their order are stored in the
  element, in the item `$NsfLensStyles`, which Notes does not show. Designer kept it when it saved a form.
  Without it, the looks stay and the names are `f1`, `p2` again.

| Fonts | |
|---|---|
| typeface and size | `Arial 10`, or `sans-serif`, `serif`, `monospace`, `multilingual`, `user-interface` for the typefaces that Notes calls Default |
| style | `bold`, `italic`, `underlined`, `struck through`, `superscript`, `subscript` |
| color | black if there is none; `white`, `red`, `lime`, `blue`, `magenta`, `yellow`, `cyan`, `dark red`, `green`, `dark blue`, `purple`, `olive`, `teal`, `gray`, `light gray`, `system color`, or any other such as `#1f4e79` |

| Paragraphs | |
|---|---|
| none of the others | `plain` |
| alignment | `centered`, `right aligned`, `justified`, `no line breaks` |
| margins | `left 3cm`, `first line 4cm`, `right 2cm`, or in percent such as `left 10%`. Without `left`, it is one inch (2.54 cm) |
| spacing | `line spacing`, `space before`, `space after` with `1.5` or `2`; 1 is the normal one, as in Designer |
| tabs | `tabs 3cm / right 6cm / decimal 9cm / centered 12cm` |
| lists | `bullets`, `circles`, `squares`, `checked boxes`, `empty boxes`, `numbers`, `letters A`, `letters a`, `Roman numbers I`, `Roman numbers i` |
| pages | `new page`, `keep with next`, `keep together` |
| hiding | `hidden when reading`, `hidden when editing`, `hidden when printing`, `hidden when copying`, `hidden in the preview`, `hidden when editing in the preview`, `hidden in Notes`, `hidden on the web`, `hidden on mobile devices`, `hidden when embedded`, `hidden by a formula` |
| direction | `right to left` |

A style with `hidden by a formula` has a section with the formula. The paragraphs are hidden when it is true:

```text
---- styles ----
font default: Arial 10
paragraph default: tabs 6cm
paragraph company: tabs 6cm, hidden by a formula
paragraph hint: left 4cm, hidden by a formula

---- text ----
Kind:	[Kind]
{company}VAT number:	[VAT]
{hint}Only companies need a VAT number.

---- paragraph company, hint, hide when (formula) ----
Kind != "Company"
```

- Styles with the same formula share a section. A change there counts for all of them. To give one another formula, write a section of its own.
- The line of the style and the section belong together: one without the other is a mistake.
- In exports of version 0.4.0 and older, these headings had numbers instead of names. Export such a design again before you edit it.
- A formula is not shown if no line has the style, or if it is stored but switched off. It stays in the element.

### The section `text`

| In the text | Meaning |
|---|---|
| a line | a paragraph, or a line break in one |
| `[Subject]` | the field `Subject` |
| `[Send]` | the button `Send`, if the section [`buttons`](#the-section-buttons) has this name, and a field if it is in the section `fields` |
| `[subform: Address]` | a subform, alone in its line or cell |
| `[computed subform: s1]` | a subform whose name comes from the formula in the section `computed subform s1, value (formula)`. The names `s1`, `s2` are their numbers in the text |
| `[computed: total]` | a computed text with the formula in the section `computed text total, value (formula)`. The name is its ID for HTML; without one it is `c1`, `c2` and so on, its number in the text |
| `[image: logo.gif]` | the image resource `logo.gif`. If it is there again, a number follows, such as `[image: logo.gif (2)]` |
| `[computed image: i1]` | an image whose name comes from the formula in the section `computed image i1, value (formula)` |
| `[embedded image: e1]` | an image that is stored in the element itself, or one of another database |
| `[horizontal rule: 50% wide, 0.1cm high, red to blue, flat]` | a horizontal rule. All properties can be missing: `[horizontal rule]` is as wide as the window. One or two colors are possible, and widths such as `5cm wide` |
| `[view: Orders]`, `[outline: Menu]` | an embedded view or outline, whose look is in the section [`embedded elements`](#the-section-embedded-elements). If it is there again, a number follows, such as `[view: Orders (2)]` |
| `[computed view: v1]`, `[computed outline: o1]` | an embedded view or outline whose name comes from the formula in the section `computed view v1, value (formula)` or `computed outline o1, value (formula)` |
| `[date picker: d1]`, `[file upload: f1]`, `[folder pane: f1]`, `[group scheduler: g1]`, `[link icon: l1]` | [other embedded elements](#other-embedded-elements), with their numbers in the text |
| `[navigator: Main]`, `[editor: Customer]` | an embedded navigator; an editor with the form `Customer`. `[computed navigator: n1]` and `[computed editor: e1]` take the name from a formula |
| `[section s1]` and `[end of section s1]` | each in a line of its own: people can collapse the lines between them to a title, which is in the section [`sections`](#the-section-sections) |
| `[hotspot h1]our website[end of h1]` | a link, a pop-up or an action hotspot: people click on what is between the marks. What it does is in the section [`hotspots`](#the-section-hotspots) |
| `[end of header area]` | the lines in front of it are the [header area](usage.md#header-area-of-forms) of the form, which stays when people scroll |
| `[table t1]` and `[end of table]` | the lines between them are the cells of the table `t1`, whose look is in the section [`tables`](#the-section-tables) |
| <code>&#124;&#124;</code>, <code>&#124;</code> in front of a text or alone | the first cell of a row, the next cell. More lines of a cell have no mark |
| <code>&#124;&gt;</code>, <code>&#124;v</code> | a cell that is merged with the one at its right or below it. The last cell, at the bottom right, has the contents |

Empty paragraphs are left out.

### The section `fields`

Each field has a line `<name>: <type>, <kind>`, in the order of the form:

- **Types:** `text`, `number`, `date/time`, `names`, `authors`, `readers`, `rich text`, `choices` (check boxes, radio buttons, lists),
  `password`, `color`, `time zone`, `rich text lite`, `formula` and `other`.
- **Kinds:** `editable`, `computed`, `computed for display`, `computed when composed`.
- `shared` is a reference to a shared field, as in `Country: shared` or, if the form has a copy of it, `Country: text, editable, shared`. Notes
  always uses the shared field. Its properties are therefore changed in [its own file](usage.md#shared-fields).
- `description:` is the help of the field, and each `choice:` one of the choices of a list, unless a formula calculates them.

Below it are its other properties, each in a line with four spaces in front. Those with their usual value are left out.

| Property | Values |
|---|---|
| `hint` | the text in the empty field |
| `options` | see below, separated by commas |
| `shown as` | `dialog list`, `check boxes`, `radio buttons`, `combo box` or `list box`; then `3 columns`, and `inset border`, `single border` or `no border` |
| `control` | a control of the operating system: `5cm wide`, `50% wide` or `20 characters wide`; `1cm high`; `grows` or `as high as the font`; `several lines`; `aligned with the text`; a border, except for choices; `background white` or another color. Combo boxes, list boxes, color fields and time zone fields always have one: without this line they get `2.54cm wide, 0.635cm high`, and the last two `2.54cm wide, 0.508cm high, several lines`, as in Designer, when their properties are written |
| `typed separators` | between several values, when they are entered: `space`, `comma`, `semicolon`, `new line`, `blank line` |
| `shown separator` | one of them, or `none` |
| `numbers`, `dates` | the same formats as in [columns](usage.md#fonts-numbers-and-dates-of-columns) |
| `chosen from` | `address book`, `access control list`, or `view "People", column 2, database "names.nsf"` |
| `tab order` | a number |
| `HTML id`, `HTML class`, `HTML style`, `HTML title`, `HTML attributes` | texts for browsers |

| Option | Meaning |
|---|---|
| `several values` | the field is a list |
| `new values` | values that are not in the list are possible |
| `initial focus` | the cursor is here when the document opens |
| `refresh on change` | another choice calculates the fields of the form again |
| `refresh choices` | the choices are calculated again when the document is refreshed |
| `calculated after validation` | the field is calculated after the input validation |
| `no button`, `no brackets` | without the button for the choices, without the brackets around the field |
| `only for editors` | needs the access of an editor |
| `signed`, `encrypted` | when a document is signed or encrypted |
| `tab leaves the field` | instead of adding a tab |
| `names while typing`, `names on refresh` | looks names up |
| `online status` | shows who is online |
| `exiting on change` | runs the script `Exiting` when the value changes |
| `applet in browsers`, `own control in browsers` | how a browser shows the field |
| `fields as values` | for formulas: names of fields stay as they are |
| `stored as MIME` | for rich text |

### The section `buttons`

Each button in the text has a line `<name>: <properties>`, in the order of the text. The text places it with its name in brackets.

```text
---- text ----
[Save] [Close]

---- buttons ----
Save: at most 5.08cm wide, 1 line, rounded, default
    font: Arial 9, bold
    background: #1f4e79
Close: as wide as its label, cancel
    label: Close window
```

| Property | Meaning |
|---|---|
| `at most 5.08cm wide, 1 line` | as wide as the label up to this width; then the label goes on in as many lines |
| `at least 5cm wide`, `5cm wide`, `20 characters wide`, `as wide as its label` | other widths |
| `no wrapping` | the label is not divided into lines |
| `rounded`, `square` | the corners; else as the system has them |
| `right to left` | the direction of the label |
| `OK`, `cancel`, `help` | what the button is for |
| `default` | the button of the enter key |

| Line below | Values |
|---|---|
| `label` | the text on the button, if it is not the name |
| `font` | as in [`styles`](#the-section-styles), such as `Arial 9, bold, red`; usually `sans-serif 10` |
| `background` | a color or `none`; usually the color of the system |
| `HTML id`, `HTML class`, `HTML style`, `HTML title`, `HTML attributes`, `HTML name` | texts for browsers |

The name is the label. If a field or another button has it already, a number follows, such as `Close (2)`; brackets become
parentheses, and a button without a label is `unnamed`.

### The section `images`

Only images with something unusual have a line `<name>: <properties>`, in the order of the text. Like the sections `fields` and
`buttons`, this one is in front of all formulas and scripts.

```text
---- text ----
[image: logo.gif] Order [computed image: i1]

---- images ----
logo.gif: 5cm wide, 2cm high, middle
    alternate text: Our logo
    caption: Since 1950
i1: right
```

| Property | Meaning |
|---|---|
| `5cm wide, 2cm high` | the size, if it is not that of the image |
| `top`, `middle`, `bottom`, `baseline` | its place in the line; usually `baseline` |
| `left`, `right`, `around` | the text flows around it: the image is at the left or right, or the text is at both sides. With `around`, the usual place is `top` |

| Line below | Values |
|---|---|
| `resource` | the name of the image resource, if the name in the text cannot show it, as with brackets |
| `alternate text`, `caption` | texts |
| `caption place` | `below` (usual) or `center` |
| `caption font` | as in [`styles`](#the-section-styles); usually `sans-serif 9` |
| `HTML id`, `HTML class`, `HTML style`, `HTML title`, `HTML attributes`, `HTML name` | texts for browsers |

### The section `embedded elements`

Each embedded view, outline and [other element](#other-embedded-elements) of the text has a line `<kind> <name>: <size and options>`, in the order of the text. Lines below it have the other
properties that are not the usual ones:

```text
---- text ----
[outline: Menu]
[view: Orders]
[computed view: v1]

---- embedded elements ----
outline Menu: 5cm wide, as high as its contents, no scrollbars
    target frame: Contents
    title: simple
    title font: sans-serif 11, bold, white
    title background: #1f4e79
    top level under the mouse: red
    top level entry: 0.7cm high
view Orders: 100% wide, 5cm high, scrollbars
    border: solid 1px, gray
computed view v1: 12cm wide, 5cm high, no header

---- computed view v1, value (formula) ----
@If(IsManager; "All"; "Mine")

---- view Orders, single category (formula) ----
Region
```

The section `view Orders, single category (formula)` shows only the documents of one category, without the categories themselves.

| Property of a view | Meaning |
|---|---|
| `100% wide`, `8cm wide` | the width, as a part of the window or fixed |
| `5cm high`, `as high as the window` | the height |
| `scrollbars`, `thin scrollbars` | usually none |
| `no header` | without the titles of the columns |
| `action bar` | shows the actions of the view |
| `selection margin`, `not the margin of the view` | the margin at the left for selecting documents, and whether the option of the view does not count |
| `selection follows the mouse` | the entry under the mouse is selected |
| `transparent` | without the background of the view |
| `entries as links` | on the web |
| `only the current thread`, `calendar entries summarized`, `latest first` | options for conversations and calendars |

| Line below a view | Values |
|---|---|
| `target frame`, `double click frame` | the frames where a click and a double click open a document; `by a formula` stands for one that a formula selects |
| `on the web` | `HTML` (usual), `applet` or `as in the view` |
| `lines on the web` | the number of documents |
| `name` | a name for formulas and scripts |
| `border` | as in [`tables`](#the-section-tables), such as `solid 1px, gray` |
| `element` | the name of the view, if the name in the text cannot show it, as with brackets |

| Property of an outline | Meaning |
|---|---|
| `100% wide`, `6cm wide`, `as wide as its contents`, `20 characters wide` | the width |
| `5cm high`, `as high as its contents`, `as high as the window` | the height |
| `flat` | shows one level at a time, not a tree |
| `horizontal` | the entries are next to each other |
| `no twisties`, `twisties of the system` | the signs for opening entries |
| `no scrollbars` | even if the outline is too large |
| `contents of views` | opens views and folders inside of the outline |
| `unread marks of folders`, `unread marks of folders kept` | options for the numbers of unread documents |
| `one font`, `one background` | the lower levels look like the top level |

| Line below an outline | Values |
|---|---|
| `target frame`, `name`, `element`, `border`, `on the web` | as for views, but without `as in the view` |
| `root entry` | shows only the entries below this one |
| `opened` | the levels that are open at first: `as saved` (usual), `all`, `first level` or `none` |
| `title` | `none` (usual), `simple` or `hierarchical` |
| `background`, `background image` | a color; an image resource between quotes, then perhaps `tiled`, `tiled vertically`, `tiled horizontally` or `resized`, such as `"back.gif", tiled` |
| `twistie image` | an image resource between quotes |
| `image label` | a text for all images |
| `column width` | the distance of entries that are next to each other |

The title and the entries have more lines. Their names begin with `title`, `top level` or `sublevel`:

| Line | Values |
|---|---|
| `title font` | as in [`styles`](#the-section-styles), with the color |
| `top level selected`, `title under the mouse` | the color of the text of the selected entry, and under the mouse. The title cannot be selected |
| `title background`, `top level background selected`, `title background under the mouse` | the same for the background |
| `title background image` | as `background image` |
| `title entry` | height and place, such as `0.8cm high, 0.5cm from the left, 0.1cm from the top` |
| `title label`, `title image` | the place in the entry, such as `left, 0.3cm from the left`. Possible are `top left`, `top`, `top right`, `left`, `middle`, `right`, `bottom left`, `bottom` and `bottom right` |

#### Other embedded elements

```text
date picker d1: 8cm wide, 5cm high, proportional
    header color: teal
editor Customer: 100% wide, 5cm high, scrollbars
    name: Detail
file upload f1: usual size
    HTML class: files
navigator Main: usual size
    database: 85255F6B:005A8AFA
link icon l1: document "FEDCBA9876543210FEDCBA9876543210" in database 85255F6B:005A8AFA
    comment: The contract
```

| Element | Its line | Lines below |
|---|---|---|
| `date picker` | `usual size`, or a width and height as for views, or `as wide as the window`; `proportional`: the font fits the size | `target frame`, `font`, `header color`, `background`, `border` |
| `editor` | a width and height as for views; `scrollbars` or `thin scrollbars`; `without action bar`, that of the form | `name`: the `target frame` of the embedded view whose documents it shows; `border`, `element` |
| `file upload` | `usual size` | `HTML id`, `HTML class`, `HTML style`, `HTML title`, `HTML attributes` |
| `folder pane` | `usual size` | `font` |
| `navigator` | `usual size` | `database`: the replica ID of another one, or `mail file`, `address book` or `subscriptions`; `element` |
| `group scheduler` | its size. Nothing of it can be changed here | |
| `link icon` | what it leads to: `document "…"`, which can have `in view "…"`, or `view "…"`, both with the universal ID and perhaps `in database …`, or `database …`. With `link made in Designer`, the target is missing | `comment`: a hint that Notes shows; `server`, `anchor`, `target frame` |

`font` is as in [`styles`](#the-section-styles), with the color; that of a folder pane can only have the 240 colors of Notes. Other elements, such as applets and objects of other programs, are not shown.

### The section `hotspots`

Links, pop-ups and texts or images that do something after a click. Each has two marks in the text, and a line with its kind:

```text
---- text ----
See [hotspot h1]our website[end of h1] or [hotspot help]the help[end of help].

---- hotspots ----
h1: link to URL "https://www.example.com"
    frame: Main
help: pop-up on click, highlighted
    text: Please fill in all fields.
    text: The number comes from the last invoice.
```

- **Names:** a name is the ID for HTML. Hotspots without one have the names `h1`, `h2` and so on, in the order of the text. Own names consist of
  letters, digits, `-` and `_`; `table`, `header` and those like `h1` are not possible.
- Everything that a line can have can be between the marks: texts, images and fields, but no other hotspot: Notes ends a
  hotspot where another one begins. The end can be in another line, but in the same cell.

| Kind | |
|---|---|
| `action` | runs a formula, LotusScript, JavaScript or [simple actions](#the-section-simple-actions): `hotspot h1, click (formula)`, `hotspot h1 (LotusScript)`, `hotspot h1, onClick (JavaScript)` or `hotspot h1, click (simple actions)` |
| `pop-up on click`, `pop-up on mouse over` | shows a text, with one line `text:` for each of its lines |
| `pop-up on click from a formula` | the same with the text from the section `hotspot h1, value (formula)` |
| `link to URL "https://…"` | |
| `link to page "Menu"` | in the same way `form`, `view`, `folder`, `frameset` and `navigator` |
| `link to view "Orders" in database 852573AB:00112233` | the other contents are those of [frames and entries](#contents-of-frames-and-entries) |
| `link to document "FEDC…3210" in view "0123…CDEF" in database 85255F6B:005A8AFA` | by the universal IDs of the document and the view, each with 32 digits; the view and the database can be missing |
| `link to database 85255F6B:005A8AFA` | |
| `link to URL from a formula`, `link to page from a formula`, … | the section `hotspot h1, value (formula)` calculates the address or the name |
| `link to element from a formula` | the section `hotspot h1, kind of the element (formula)` calculates the kind as well |
| `link made in Designer` | a link by its number in a list of the element, if the list does not have it. It stays as it is |

`with a border` can follow after the kind, and `highlighted` after that of a pop-up.

| Property | |
|---|---|
| `text` | a line of the text of a pop-up |
| `frame` | the frame that shows the target. If a formula calculates it, it is in the section `hotspot h1, target frame (formula)` |
| `HTML id` | only of hotspots with a number instead of a name |
| `HTML class`, `HTML style`, `HTML title`, `HTML attributes` | texts for browsers |

If a new link by an ID does not say in which database it leads, it gets the one that it is written to: without one, Notes looks for the ID in another database. The same is true for entries of outlines
and for frames. Links without a database that are there already stay as they are.

The comment and the server that a link to a document, view or database can have are not shown. They stay if the link stays the same.

### The section `sections`

Each section of the text has a line with its name and state, in the order of the text:

```text
---- text ----
[section s1]
Street: [Street]
[end of section s1]

---- sections ----
s1: collapsed
    title: Address
    title font: sans-serif 10, bold, dark blue
    border: single line, teal
    when editing: expanded
```

| In the line | Meaning |
|---|---|
| `collapsed`, `expanded` | the state at first |
| `title from a formula` | the section `section s1, title (formula)` calculates the title |
| `controlled access` | a field says who can change the contents. Such sections can only be made in Designer |

| Line below | Values |
|---|---|
| `title` | the text that is always visible |
| `title font` | as in [`styles`](#the-section-styles), with one of the 240 colors of Notes; usually `sans-serif 10`. Of other colors, the message names the nearest |
| `border` | `none`, `shadow`, `single line`, `double line`, `triple line`, `two lines`, `window title`, `gradient`, `tab` or `diagonal tab`, and its color; usually `none, teal` |
| `when reading`, `when editing`, `when printing`, `in the preview` | `expanded` or `collapsed`: what happens by itself |
| `title when expanded` | `hidden`: the title is only shown if the section is collapsed |
| `preview only` | `yes`: it is a section only in the preview; elsewhere, its lines are always shown |

### The section `tables`

Each table in the text has a line `<name>: <width and kind>`, in the order of the text, also those inside of others:

```text
---- styles ----
font default: Arial 10
paragraph default: plain
cell default: no lines
cell head: background #1f4e79, no lines, centered vertically

---- text ----
[table prices]
||{head} Article
|{head} Price
|| [Article]
| [Price]
|>
| [Remarks]
[end of table]

---- tables ----
prices: fixed width
    columns: 5cm, 3cm
    background: every second row #eeeeee, others white
    frame: solid 1px, gray
    cell 1,2 HTML class: price
```

The name is the HTML ID of the table. A table without one is called `t1`, `t2` and so on, with its number in the text. Each row has the same number
of cells, and `columns` has a width for each. Merged cells are a rectangle: in its last row, all cells but
the last one have `|>`, and in the rows above it, all have `|v`:

```text
||v
|v
| A
||>
| Two columns and two rows
| B
```

| Width | |
|---|---|
| `fixed width` | the sum of the columns; also `at the center` and `at the right` |
| `between the margins`, `as wide as the window` | the columns can have a part of it, in percent |

| Kind and options | Meaning |
|---|---|
| none | all rows are shown |
| `tabs` | one row, and a tab for each; also `at the left`, `at the bottom`, `at the right` |
| `captions` | a click on the title of a row opens it |
| `tabs by a field`, `row by a field` | the field that is called `$` and the HTML ID has the name of the row |
| `next row by a click`, `next row by time`, `next row by time once`, `next row by a click with transition` | the rows are shown one after the other |
| `tabs of equal width` | |
| `text around it` | text can be beside the table |
| `text goes on in the next cell` | when a cell is full; this can only be set in Designer |
| `spacing of Notes 4` | the space between cells as in this version |

| Line below | Values |
|---|---|
| `columns` | the width of each, such as `5cm, 25%, 75%`; `fitted 3cm` is as wide as its contents |
| `row height`, `row spacing`, `column spacing` | the least height, and the space between the contents of cells |
| `lines` | the color, and `ridge` or `groove`; usually black |
| `background` | a color, or `every second row #eeeeee, others white`; also `every second column`, `top row`, `left column`, `right column`, `left column and top row`, `right column and top row` |
| `frame` | around the table: `solid`, `double`, `inset`, `outset`, `ridge`, `groove`, `dotted` or `dashed` with a width, then a color, `shadow 12px`, `inside 3px`, `outside 3px`. Up to four numbers are for the top, right, bottom and left, as in HTML. `image` is a frame made of an image |
| `row time` | until the next row, such as `2s` |
| `first tab`, `tab font` | the distance of the first tab from the edge, such as `10px`, and the font of all |
| `row 2 label`, `row 2 name` | the text of the tab or title, and the name for the field |
| `HTML id`, `HTML class`, `HTML style`, `HTML title`, `HTML attributes` | texts for browsers. `HTML id` is only there if it cannot be the name |
| `cell 1,2 HTML class` and others | the same for the cell in row 1 and column 2 |

The looks of cells have names in the section `styles`. `{head}` directly behind the mark of a cell gives it this look; without it, the cell has
the look `default`. The font and the paragraph style follow after the blank: `||{head} {middle}{title}Order`.

| Cells | |
|---|---|
| none of the others | `plain`: lines of one pixel |
| color | `background red`, `background red to white` from top to bottom, also with `from the left`; `transparent`, `system color` |
| lines | `no lines`, `lines 2px`, or `lines 1px 0px 1px 0px` for the top, right, bottom and left |
| place of the contents | `centered vertically`, `bottom` |
| image | `image "back.gif"`, then `once`, `tiled`, `tiled vertically`, `tiled horizontally`, `resized` or `centered`; `image by a formula` |
| for screen readers | `column header`, `row header` |
| change of rows | `transition left to right`, `rolling`, `top to bottom`, `wipe`, `boxes`, `explode`, `dissolve` |

### Headings

| Place | Events and formulas |
|---|---|
| none: the form, subform or page | see [Events of forms, views and the database](#events-of-forms-views-and-the-database) |
| `globals` | the LotusScript for the whole form |
| `field <name>` | `default value` (the value of a computed field), `input translation`, `input validation`, `choices`, `input enabled`, `group label`, `online name`, `HTML attributes`, `onFocus`, `onBlur`, `onChange` and others |
| `button <name>` | `click`, `onClick` and others |
| `hotspot <name>` | `click`, `onClick` and others; `value`, `kind of the element` and `target frame`. See [The section `hotspots`](#the-section-hotspots) |
| `computed text <name>`, `computed subform <name>`, `computed image <name>`, `computed view <name>`, `computed outline <name>`, `embedded element` | `value` (the formula for the text or the name) |
| `view <name>`, `computed view <name>` | `single category` |
| `actions` | `bar image`, `button image`: the names of these images. See [Actions](#actions) |
| `action <title>` | `click`, `hide when`, `label`, `parent label`, `value`, `name of a resource` (that of the image), `onClick`; without an event, it is LotusScript. See [Actions](#actions) |
| `paragraph <style>`, `paragraph <style>, <style>` | `hide when`: hides the paragraphs with these styles. See [The section `styles`](#the-section-styles). Elements without a section `styles` have `paragraph style <number>` |
| `background` | the name of a picture |
| none, `onClick` | an image or a part of the text that can be clicked on |
| `frame <name>` | `caption`, `name of the element`, `kind of the element`. See [Framesets](#framesets) |
| `entry <n> <text>` | `label`, `click`, `image`, `target frame`, `hide when`, `name of the element`, `kind of the element`. See [Outlines](#outlines) |

`name of a resource` and `kind of a resource` belong to images in layout regions and other elements that a formula selects. JavaScript events with `(client)` are those
for the Notes client, the others those for the browser. `form action B` and `event <n>` are events whose names are not
known.

### Events of forms, views and the database

These headings have no place: they belong to the element itself. Such sections can be added and removed.

| Element | Formulas |
|---|---|
| form | `window title`, `HTML head`, `HTML body`, `web query open`, `web query save`, `submit`, and all of a subform |
| subform | `help request`, `query open`, `post open`, `query mode change`, `post mode change`, `query recalc`, `post recalc`, `query save`, `post save`, `query send`, `post send`, `query close`, `load`, `unload` |
| page | `window title`, `HTML head`, `HTML body`, `help request`, `query open`, `post open`, `query recalc`, `post recalc`, `query close`, `load`, `unload` |
| view, folder | `form` (which form opens a document), `help request`, `query open`, `post open`, `region double click`, `query open document`, `query recalc`, `query add to folder`, `query paste`, `post paste`, `query drag drop`, `post drag drop`, `query entry resize`, `post entry resize`, `query close` |
| database script | `query open`, `post open`, `query document delete`, `post document delete`, `query document undelete`, `query drag drop`, `post drag drop`, `query drop to archive`, `post drop to archive`, `query close` |

- `query add to folder` belongs to the view from which a document is moved or copied, not to the folder that gets it. The formula runs, but its
  result, also 0, does not stop Notes. In LotusScript, `Continue = False` keeps a document closed in `Queryopendocument`.
- `LotusScript` without a place has the procedures for the same events, such as `Sub Queryopen(…)`. Notes runs a formula or a procedure for
  an event, but not both.
- JavaScript for the element itself: `onLoad`, `onUnload`, `onHelp`, `JS header`, and in forms `onSubmit` and others.

### What can be edited

- [Properties of the form, subform or page](usage.md#properties-of-forms).
- [Texts, fields and lines](usage.md#lines-and-fields-of-forms): change, add, remove, move.
- [Properties of fields](usage.md#properties-of-fields): change, add, remove.
- [Buttons](usage.md#buttons-in-forms): change, add, remove, move.
- [Fonts and paragraph styles](usage.md#fonts-and-paragraph-styles-of-forms): change, name, add, assign.
- [Header area](usage.md#header-area-of-forms) of forms: add, change, move, remove.
- [Tables](usage.md#tables-in-forms): change their look and that of their cells; add and remove tables, rows, columns and lines in cells; merge cells.
- [Embedded views and outlines](usage.md#embedded-views-and-outlines): change, add, remove, move.
- [Actions](usage.md#actions-of-forms-and-views): change, add, remove, move.
- [Names, access and protection](usage.md#names-access-and-protection).
- [Formulas and scripts](usage.md#formulas-and-scripts-of-forms): change; for events, add and remove.
- New [forms, subforms and pages](usage.md#new-forms-subforms-and-pages).
- [JavaScript for events](usage.md#javascript-for-events): change, add.

## Views, folders and shared columns

```text
---- view ----
responses in a hierarchy: no
background: white
alternate rows: #f0f4fa
grid: none
headings: beveled
lines per row: 1
unread marks: none

---- styles ----
font default: sans-serif 10
font titles: sans-serif 9, bold, dark blue
font money: Consolas 10

---- columns ----
selection:
    SELECT Form = "Order"
column 1: Status "Status" (width 12.5, ascending, category, twistie)
    @If(Status = ""; "(open)"; Status)
column 2: $7 "Total" (width 10, right, sum, title right, shared column Total)
    Total * 1.2
  font: money
  numbers: currency, 2 decimals, thousands separators
  hidden when:
    @ClientType = "Web"
```

- The section `view` has [the options of the view](usage.md#options-of-views): colors, lines, margins, unread marks, index settings and others.
  Seven of them are always there. Another one that is not there has its usual value. Shared columns have no such section.
- A view that shows its documents in a calendar has a section `calendar` below it with [the properties of the calendar](usage.md#calendars). A list does
  not have this section. In a calendar, `headings` is there and not in `view`.
- The section `styles` has the fonts of the columns, written as [in forms](#the-section-styles). `default` is the font of all values and `titles` that of all
  titles; a column with another one has a line `font:` or `title font:` with its name. Views have no paragraph styles.
- A column has its programmatic name, its title in quotation marks, and [its properties](usage.md#formulas-and-columns-of-views) in parentheses. A column without a formula shows
  the field with this name, or a constant (`constant:`).
- `shared column Total` in the parentheses, always as the last property: the column is [a copy of this shared column](usage.md#shared-columns). With
  `formula of shared column Total`, only its formula is; title, width and look belong to the view.
- The formula is below it, with 4 spaces in front of each line; `hidden when:` hides the column. Lines with 2 spaces have
  [the fonts and the formats of numbers and dates](usage.md#fonts-numbers-and-dates-of-columns), and
  [how names look, the image of twisties, and the view that a click on the title opens](usage.md#names-twisties-and-other-views).
- An image in the background and the image of twisties can come from a formula. It is in the lines below then, with 4 spaces in front.
- Actions, [events](#events-of-forms-views-and-the-database) and scripts follow in sections of their own, as in forms. `globals` and `LotusScript` are the
  scripts of a view.

What can be edited: [options](usage.md#options-of-views), [calendars](usage.md#calendars), [formulas and columns](usage.md#formulas-and-columns-of-views), [shared columns](usage.md#shared-columns), [actions](usage.md#actions-of-forms-and-views) and [how to create views](usage.md#new-views-and-folders).

## Actions

Forms, subforms, pages, views, folders and the shared actions have their buttons and menu entries in the section `actions`:

```text
---- actions ----
bar background: white
bar line: single, light gray
button font: Segoe UI 9, dark blue
action 1: "Edit" (edit, icon 5, hidden when editing)
action 2: "Status\Done" (image "ok.gif")
action 3: "Status\-" (separator)
action 4: "Close" (shared action 2)

---- action Status\Done, click (formula) ----
FIELD Status := "done"; ""

---- action Status\Done, hide when (formula) ----
Status = "done"
```

- First come the options of the bar. `bar background` is always there, another one only if it does not have its usual value.
- Then each action has a line with its title in quotation marks and its properties in parentheses. A backslash in the title stands for a
  menu: `Status\Done` is the entry `Done` in the menu `Status`.
- What an action does, and its other formulas, are in sections below. A command of Notes such as `edit` has none.
- `shared action 2` is a copy of the shared action with this number; the other properties in its line and its sections are those of the copy.
  **Notes does not use them:** title, label, image, code and formulas come from the shared action, also if the copy is older. Only the menu
  in front of the title and the formula `parent label` belong to the copy.
- A formula can choose an image. For an action, it has the property `image by a formula`, and the formula is in the section `action Status\Done, name of a resource (formula)`.
  For the bar and its buttons, the lines are `bar image: by a formula, tiled` and `button image: by a formula`, with the sections `actions, bar image (formula)` and
  `actions, button image (formula)`. In exports of version 0.4.0 and older, these two sections were named `name of a resource (formula)`. Export such a design again before you edit it.
- An element without this section has no bar with actions.
- Some elements still have commands of old versions that Notes 6 and later ignore. They are not shown, and stay as they are.

The [usage page](usage.md#actions-of-forms-and-views) lists all options and properties.

## Framesets

The section `frames` has one line for each frame, and one for each group of rows or columns. What belongs to a group is below it, 4 spaces
further to the right:

```text
---- frames ----
columns 220px *, border 1px, border color #000000
    frame NotesNavigator, page "Navigation", links open in NotesView, no scroll bars
    rows * 40%
        frame NotesView, view "Announcements"
        frame NotesPreview, caption and arrows centered at the top, opens to 40%

---- frame NotesPreview, caption (formula) ----
"Preview"

---- window title (formula) ----
@DbTitle
```

- As in HTML, `*` is what the others leave, and `2*` twice as much as `*`. A group has rows or columns, not both; Notes does not show others.
- The number of sizes is the number of frames and groups below the line.
- A name with a comma, quotation marks or parentheses is in quotation marks: `frame "Left, top"`. A quotation mark inside of them is doubled.

| Frame | |
|---|---|
| contents | see [below](#contents-of-frames-and-entries); a frame can be empty |
| `links open in <frame>` | the frame for what is opened in this one |
| `gets the focus` | when the frameset opens |
| `no action bar`, `no header`, `simple appearance` | how a view or form is shown in the frame |
| `scroll bars`, `no scroll bars` | always or never, instead of when they are needed |
| `fixed size` | nobody can move its border |
| `3D border` | |
| `margin width 5px`, `margin height 5px` | without them, 1 pixel |
| `caption at the top`, `arrows at the left`, `caption and arrows centered at the bottom` | a bar at one side of the frame with a text, with arrows that open and close it, or both |
| `opens to 30%` | the size after a click on the arrows, also in pixels |
| `caption font (Arial 9, bold, white)`, `caption background #123456` | without them, the usual look |

| Group | |
|---|---|
| `spacing 5px` | between its frames |
| `border 3px` | the width of the borders; 0 for none |
| `border color dark blue` | also as in `#1f4e79` |

Captions and arrows are at a border to another frame or group of the same `rows` or `columns`: in `rows` at the top or bottom, in `columns` at
the left or right. The first one has no border at the top or left, the last one none at the bottom or right. A text is only possible at the top
or bottom, so frames in `columns` only have arrows. Notes shows others too, but Designer removes or moves them when it saves the frameset, so new
ones are refused. Those that a database already has can stay.

The section `frame <name>, caption (formula)` has the text of a caption, and `window title (formula)` that of the window.

## Outlines

The section `entries` has one line for each entry, 4 spaces further to the right for each level:

```text
---- entries ----
entry 1 "Projects", no contents
    entry 2 "By Date", alias "date", view "ByDate", opens in NotesView, without image, hidden on the web
entry 3 "Help", action

---- entry 3 Help, click (formula) ----
@Command([OpenHelpDocument])
```

- The numbers tell which entry of the database a line belongs to when lines are moved or changed. New lines do not need one: `entry "Orders", view "Orders"`.
- `special kind <n>` is something of Notes itself, such as the buttons of toolbars and the list of visited pages. Such an entry can be moved and removed, but
  its contents stay as they are, and there can be no new ones.

| Entry | |
|---|---|
| contents | see [below](#contents-of-frames-and-entries), or `no contents`, `action`, `all other views`, `all other folders`, `all other private views`, `all other private folders` |
| `opens in <frame>` | |
| `alias "…"` | the name in formulas |
| `popup "…"` | a hint at the mouse. Notes 14.5 does not show it, also not after Designer saved the outline |
| `image "…"`, `image from a formula`, `without image` | in front of the text; without one of them, the usual one |
| `keeps the focus` | the outline keeps it after a click |
| `hidden in Notes`, `hidden on the web` | |
| `right to left` | |

Formulas are in sections such as `entry 3 Help, click (formula)`:

| Section | |
|---|---|
| `label` | instead of the text in quotation marks |
| `click` | for `action` |
| `image` | for `image from a formula` |
| `target frame` | instead of `opens in` |
| `hide when` | |

## Contents of frames and entries

| | |
|---|---|
| `view "Orders"` | in the same way `folder`, `form`, `page`, `frameset` and `navigator` |
| `URL "https://www.example.com"` | |
| `view from a formula`, `page from a formula`, … | the section `name of the element (formula)` calculates the name |
| `element from a formula` | the section `kind of the element (formula)` calculates the kind as well |
| `database 852573AB:00112233` | a database with its replica ID |
| `view "Orders" in database 852573AB:00112233` | an element of another database |
| `document "FEDCBA9876543210FEDCBA9876543210"` | a document by its universal ID; `in view "0123456789ABCDEF0123456789ABCDEF"` and `in database 852573AB:00112233` can follow |
| `view "Calendar" in the mail file` | also `in the address book` and `in the subscriptions`: the database of the user |

A name of 32 hexadecimal digits is the universal ID of a view or folder.
The sections begin with the frame or the entry: `frame Main, name of the element (formula)`, `entry 3 Help, kind of the element (formula)`. In exports of
version 0.3.0 and older, those of framesets were named `name of a resource` without the frame. Export such a design again before you edit it.

## Agents

Each agent has a `.txt` file that says what starts it, on which documents it runs and what it may do. The formula or the LotusScript is in a
file of its own with the same name, `.formula` or `.lss`. Simple actions are in the `.txt` file:

```text
title: Weekly report

---- agent ----
enabled: yes
trigger: scheduled
schedule: every Monday at 07:00
runs on: "CN=Server/O=Acme"
documents: all documents

---- search ----
form "Order"
field "Status" contains "open"
created in the last 7 days

---- simple actions ----
set field "Status" to "reported"
send newsletter summary
    to: "Sales Team"
    subject: "Open orders"
    body:
        Good morning,
        these are still open:
    view: "Open"
    include summary: yes
```

A step or a condition that is not changed keeps its bytes in the database, also if it is moved. A changed agent loses its signature, so it has to be
[signed again](usage.md#sign-design-elements) before it runs.

### The section `agent`

Only options with another value than the usual one are shown, and `enabled` and `trigger`. A line that is removed gets the usual value again. The
whole section can be missing for new agents.

| Option | |
|---|---|
| `enabled` | `yes` or `no` |
| `trigger` | `action menu selection` (usual), `agent list selection`, `scheduled`, `after new mail has arrived`, `before new mail arrives`, `documents are created or modified`, `documents are pasted`, `server start` |
| `schedule` | for `scheduled`: `every 30 minutes`, `every 2 hours, from 08:00 to 17:00`, `every day at 01:00`, `every Monday at 01:00`, `every month on day 1 at 01:00`, or `never` |
| `weekends: no` | not on Saturday and Sunday; this and the next three are for `scheduled`, `documents are created or modified` and `server start` |
| `first day`, `last day` | such as `2027-01-31` |
| `runs on` | `any server`, `choose when enabled`, or the name of a server or user between quotes; `scheduled` needs it |
| `documents` | `all documents`, `new documents since the last run`, `new and modified documents since the last run`, `selected documents`, `all documents in the view`, `unread documents in the view`, `none`. Not for mail that has arrived, pasted and modified documents: these are the documents then |
| `formula` | for an agent with a formula: `modifies documents` (usual), `creates documents`, `selects documents` |
| `store highlights`, `background thread`, `in search bar menu` | `yes` or `no` (usual), as in the properties of Designer |
| `run as web user` | `yes` or `no` (usual) |
| `run on behalf of` | a name between quotes |
| `restricted operations` | `not allowed` (usual), `allowed`, `allowed with full administration rights` |
| `private` | `yes` or `no` (usual): only the user who signed the agent sees it |
| `remote debugging`, `public access`, `user activation`, `profile` | `yes` or `no` (usual) |

Notes checks some of these only when the agent runs, for example whether the signer has the rights for it on the server.

### The section `search`

The conditions for the documents, one in a line. All have to be true, unless `text " OR "` stands between two of them.

| Condition | |
|---|---|
| `field "Status" contains "open"` | also `does not contain` |
| `author contains "CN=Jane Doe"` | also `does not contain` |
| `form "Order", "Offer"` | one of these forms |
| `folder "Archive"` | documents in a folder or view |
| `created …`, `modified …` | `on`, `not on`, `after` or `before` a date (`2027-01-31`), `between` or `not between` two dates with `and`, `in the last`, `in the next`, `before the last` or `after the next` with a number such as `7 days` |
| `all of the words "a", "b"` | up to eight words; also `any of the words` |
| `like form "Order"` | each field below it, as in `    "Status": "open"` |
| `text " OR "` | goes into the query as it is |

### The section `simple actions`

They run one after the other. The lines below an action are indented by 4 spaces.

Actions, buttons and hotspots can have simple actions instead of a formula or script, in all elements with [actions](#actions). Their section has the same lines:

```text
---- action Done, click (simple actions) ----
set field "Status" to "done"
move to folder "Archive"
```

| Action | Lines below it |
|---|---|
| `set field "A" to "x"`, `append to field "A" "x"` | a value with several lines, instead of the one between quotes |
| `modify fields by form "Order"` | a line for each field, as in `"Status": "open"`; several values with commas |
| `run formula` | the formula; also `run formula, creates documents` and `run formula, selects documents` |
| `copy to database "a.nsf"` | – can end with `on "Server/Org"` |
| `move to folder "A"`, `copy to folder "A"`, `remove from folder "A"` | – |
| `run agent "A"` | – |
| `send mail message` | `to`, `cc`, `bcc` and `subject` with a text between quotes, or as in `subject formula:` with a formula below; `body:` with the text below, 8 spaces to the right; `include document: yes`, `include link: yes` |
| `send newsletter summary` | `to` to `body` as above; `view: "A"`, `include summary: yes`, `at least: 5 documents` |
| `reply to sender`, `reply to all` | `body:`, `include document: yes`, `once per person: yes`, `also to mail from agents: yes` |
| `send document`, `mark document read`, `mark document unread`, `delete from database` | – |

- `unknown action 0x…` and `unknown condition 0x…` stand for something that this version does not understand. They can be moved and removed.
- In an agent with code, there are no simple actions, and an action, button or hotspot has either these or other code. An agent whose only action is a formula is a `.formula` file.

## Database properties

What Notes and Designer show in the dialog "Application Properties" is in the file `database/Properties.txt`. It begins with the section
`properties`. Behind it are sections for [replication](#which-documents-a-replica-gets) and [archiving](#archiving), if the database has such settings.

```text
---- properties ----
title: Projects
categories: Office, Sales
inherits from template: StdProjects
open in Notes: frameset "Main"
about document: never
open in browsers: first document in view "All"
soft deletions: yes
undelete within: 72 hours
```

A property that is missing has its usual value. `title`, `open in Notes` and `open in browsers` are always there. To set a property back,
remove its line.

| Property | Values | Usual |
|---|---|---|
| `title` | text, up to 96 bytes | |
| `categories` | for the database catalog, separated by commas | none |
| `type` | `standard`, `library`, `directory`, `light directory`, `personal journal`, `multi-database search`, `portfolio`, `mail file`, `mailbox`, `subscriptions` | `standard` |
| `template name` | makes the database a template with this name | none |
| `advanced template` | `yes`, `no`: listed as an advanced template | `no` |
| `single copy template` | `yes`, `no` | `no` |
| `copy profile documents` | `yes`, `no`: new databases from this template get them | `no` |
| `inherits from template` | the name of the template that a design refresh uses | none |
| `refresh design on admin server only` | `yes`, `no` | `no` |
| `open in Notes` | `last view`, `about document`, `frameset "…"`, `page "…"` and `navigator "…"` (at the place of the navigator), `XPage "…"`, `composite application`, `first attachment of the about document`, `first link of the about document`. After a page or navigator, ` in a window of its own` is possible | `last view` |
| `restore last view` | `yes`, `no`: as the person left it | `no` |
| `about document` | when it is shown: `first time`, `when changed` (and the first time), `never` | `first time` |
| `preview pane` | `bottom`, `bottom right`, `right` | `bottom` |
| `XPages run on the server` | `yes`, `no`: if the database is on one | `no` |
| `open in browsers` | `as in Notes`, `about document`, `frameset "…"`, `page "…"`, `navigator "…"`, `XPage "…"`, `first document in view "…"`, `first link of the about document`. `a chosen document` can only be read | `as in Notes` |
| `open by URL` | `yes`, `no` | `yes` |
| `SSL required` | `yes`, `no` | `no` |
| `JavaScript in pages` | `yes`, `no`: the server uses JavaScript when it makes pages | `yes` |
| `enhanced HTML` | `yes`, `no` | `no` |
| `Client Application Access` | `yes`, `no`: the database can be opened with it | `yes` |
| `Domino data service` | what programs can read with it: `never`, `views`, `views and documents` | `never` |
| `theme for XPages` | a name | none |
| `operating system theme` | `yes`, `no`: Notes uses it for this database | `no` |
| `list in catalog` | `yes`, `no` | `yes` |
| `show in open dialog` | `yes`, `no` | `yes` |
| `multi-database index` | `yes`, `no`: part of the index for searches in several databases | `no` |
| `background agents` | `yes`, `no` | `yes` |
| `stored forms` | `yes`, `no`: documents can bring their form | `yes` |
| `images last` | `yes`, `no`: images are loaded after the text | `no` |
| `document locking`, `design locking` | `yes`, `no` | `no` |
| `external connections` | `yes`, `no`: with data connection resources | `no` |
| `export of views` | `yes`, `no` | `yes` |
| `multilingual` | `yes`, `no` | `no` |
| `default language`, `default sort order` | a code such as `de` or `de-AT` | none |
| `Unicode sorting` | `yes`, `no` | `no` |
| `unread marks`, `modified documents unread` | `yes`, `no` | `yes` |
| `replicate unread marks` | `never`, `clustered servers`, `all servers` | `never` |
| `soft deletions` | `yes`, `no`: deleted documents go to the trash first | `no` |
| `undelete within` | how long they stay there: `1 hours` to `9999 hours` | `48 hours` |
| `transaction logging`, `overwrite free space` | `yes`, `no` | `yes` |
| `last access times` | `yes`, `no`: also when a document was only read | `no` |
| `response hierarchy` | `yes`, `no`: for `@AllChildren` and `@AllDescendants` | `yes` |
| `response thread history` | `yes`, `no`. The dialog of Notes only allows it together with the response hierarchy | `no` |
| `track replies and forwards` | `yes`, `no`: a mail shows that it was answered | `no` |
| `optimized document table` | `yes`, `no`: for faster updates of views that select a form | `no` |
| `headline monitoring`, `simple search` | `yes`, `no` | `yes` |
| `Solr search` | `yes`, `no` | `no` |
| `automatic view updates` | `yes`, `no`: the server updates the views | `yes` |
| `out of office service` | `yes`, `no` | `no` |
| `more fields` | `yes`, `no`: more field names than in old versions. Only Notes can change it; without the line, it stays as it is | `yes` |
| `entries in $Revisions`, `entries in $UpdatedBy` | `unlimited`, or 1 to 999 | `unlimited` |
| `compress design`, `compress documents` | `yes`, `no`, for what is saved from then on | `no` |
| `LZ1 for attachments` | `yes`, `no`, for new attachments | `no` |
| `DAOS` | `yes`, `no`: a server stores large files outside of the database | `no` |
| `replication` | `yes`, `no` (switched off for now), `never` | `yes` |
| `replication priority` | `low`, `medium`, `high`: for schedules that go by it | `medium` |
| `send deletions` | `yes`, `no`: other replicas delete the same documents | `yes` |
| `send title` | `yes`, `no`: other replicas get the title and the categories when they change | `yes` |
| `send local security` | `yes`, `no`: other replicas get changes of the encryption for local copies | `no` |
| `receive deletions` | `yes`, `no`: documents that were deleted in other replicas are deleted here, too | `yes` |
| `shorten documents` | `yes`, `no`: this replica gets documents without attachments and with only a part of large texts | `no` |
| `purge interval` | `1 days` to `9999 days`. Notes removes deletion stubs that are older, [and more](usage.md#replication-and-archiving) | `90 days` |
| `remove old documents` | `yes`, `no`: **Notes deletes documents** that were not changed within the purge interval | `no` |
| `ignore changes before the purge interval` | `yes`, `no`: the replica takes no documents whose last change is older, so that deleted ones do not come back | `no` |

[What to know before changing them](usage.md#database-properties) is on the usage page.

### Which documents a replica gets

Each section `replication` is for one computer and one server it gets documents from, as in the dialog "Replication Options" under "Space Savers" and "Advanced".
There can be several:

```text
---- replication ----
computer: any
from: any
formula: SELECT Form = "Order" & Status != "done"

---- replication ----
computer: CN=Hub/O=Acme
from: any
views: "Orders", "Customers"
elements: documents, design, agents
fields: Form, Number, Status
```

| Line | Meaning | Without it |
|---|---|---|
| `computer` | the server or person whose replica gets the documents, or `any` | `any` |
| `from` | the server they come from, or `any` | `any` |
| `views` | only documents in these views and folders | all |
| `formula` | only documents that it selects. A formula with several lines begins below, with four spaces in front of each line | all |
| `elements` | what is replicated at all: `documents`, `design`, `agents`, `access control list`, `replication rules`, or `none` | all but the rules |
| `fields` | only these fields of the documents, separated by commas | all |
| `other settings: yes` | something that the text does not show. The line can be kept, not added | |

- A rule has views or a formula, not both.
- Rules without any limit are left out, unless another rule for `any` has one: then they are exceptions from it.
- Each computer needs a rule `from: any`. The program adds it if it is missing and has no limits, and asks for it otherwise.

### Archiving

`archiving` has the settings for all archives, and each section `archive criteria` says which documents are archived where:

```text
---- archiving ----
schedule: 12:00 on Monday, Friday
log: "archive\l_orders.nsf"

---- archive criteria ----
name: Old orders
enabled: yes
documents: not modified for 7 months
views: "Done"
archive: "archive\a_orders.nsf"
keep: summary
```

| Line in `archiving` | Meaning | Without it |
|---|---|---|
| `schedule` | when Notes archives by itself: a time, and the days from `Sunday` to `Saturday` | never |
| `delete documents with responses` | `yes`, `no`: also if some of the responses are not archived | `no` |
| `log` | the path of a database that lists what was archived | no log |
| `links in log` | `yes`, `no`: links to the archived documents | `no` |
| `other settings: yes` | something that the text does not show, such as archiving on a server. It can only be kept | |

| Line in `archive criteria` | Meaning | Without it |
|---|---|---|
| `name` | each name is there once | needed |
| `enabled` | `yes`, `no` | `no` |
| `documents` | `not modified for 12 months`, `older than 2 years`, `expired for 5 days`, each with a number of `days`, `months` or `years`; or `selected by hand` | needed |
| `views` | only documents in these views and folders; not with `selected by hand` | all |
| `archive` | the path of the archive, or `nothing`: the documents are deleted without a copy | Notes chooses `archive\a_` and the name of the file |
| `keep` | what stays of an archived document: `nothing`, `summary`, `summary and 40 KB` | `nothing` |
| `other settings: yes` | something that the text does not show. Only Notes can change these criteria | |

## Shared actions, help documents and the database script

- The shared actions of a database are one element with the section [`actions`](#actions), and a section for each formula and script. There,
  `shared action 2` is the number of the action itself, by which its copies in forms and views know it. A database can have several of them.
  [How to add, move and remove them](usage.md#shared-actions) is on the usage page.
- The help documents are `help/About.txt` ("About This Application") and `help/Using.txt` ("Using This Application"). They have the
  same sections as [a page](#forms-subforms-pages-and-shared-fields), but no events of their own.
- The database script is the code for the events of the database. `database-script/Database Script.lss` has its LotusScript, and
  `Database Script.txt` the first lines and [the formulas](#events-of-forms-views-and-the-database).
- A database can have one of each. [How to create them](usage.md#help-documents-and-the-database-script) is on the usage page.

## What the text does not contain

This list was made by comparison with the DXL that Notes 14.5.1 exports for the design of three of its templates (mail, address book, team room). It
names what Notes knows about an element and the text does not show.

| Element | Not in the text |
|---|---|
| All | hidden on the web or in Notes (except for forms, subforms and pages), versions and authors. Partly in `index.json` as `flags` |
| Images, files, style sheets, script libraries | the language, as they have no text with first lines. It is in `index.json` as `language` |
| Text of forms and pages | effects such as shadow, highlighted text; two paragraph styles that differ only in something that the text does not show; page breaks; horizontal rules with attributes for browsers |
| Tables | the left margin, which is that of the paragraph with the table; how many cells a merged one covers in each direction, if the marks leave it open; the image of a frame; effects in the font of tabs |
| Layers | where they begin and end |
| Images | the frame around them; areas that can be clicked on, except for their formulas and scripts; the database of an image from another one; images in layout regions |
| Links and hotspots | the comment and the server of links to documents, views and databases; hotspots that begin and end in different cells |
| Embedded elements | the look of group schedulers; applets and other objects; outlines, navigators and editors without a fixed or computed name; formulas for target frames |
| Fields | what a field of the type rich text lite can contain, and its help text |
| Forms | when an object is launched, the data connection and encryption keys for new documents |
| Actions | actions for swiping on mobile devices and for composite applications |
| Views | link column, views without a server index, settings for browsers, conversations and narrow windows |
| Columns | own images for the icons; the profile document with the colors of users; settings for browsers and XPages |
| Framesets | HTML names and attributes |
| Outlines | – nothing found for the entries |
| Agents | that an agent is hidden from old versions of Notes, the web or Notes itself |
| Database | the publishing date for CD-ROMs, archiving on a server, encryption, the full-text index, and the navigators of older versions |

**In the text, but not editable:**

- the title of shared fields, shared actions, help documents and the database script
- the types `rich text lite`, `formula` and `other` of a field; [more limits for forms](usage.md#lines-and-fields-of-forms)

**Not examined:** the three templates have no
layout regions and no forms with Java applets; what the text shows of them was not compared.
