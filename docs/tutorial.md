# Tutorial: from Notes to VS Code and back

This tutorial changes a small Notes database without Designer: first by hand in Visual Studio Code, then with files and Git, and at the end with an AI
program. After each round, the result is opened in Notes. It takes about half an hour.

```mermaid
flowchart TB
    A[orders.nsf] -->|Create Working Copy| B[orders.work.nsf]
    B -->|open as folder| C[forms, views, agents<br>as text files]
    C -->|edit and save| B
    B -->|check in Notes| D{fine?}
    D -->|no| C
    D -->|yes| E[take the changes over]
```

- [Before you start](#before-you-start)
- [1. Look at the design](#1-look-at-the-design)
- [2. Create a working copy](#2-create-a-working-copy)
- [3. Change the form](#3-change-the-form)
- [4. Change the view](#4-change-the-view)
- [5. Check the result in Notes and Designer](#5-check-the-result-in-notes-and-designer)
- [6. Take the changes over](#6-take-the-changes-over)
- [The same with files and Git](#the-same-with-files-and-git)
- [Let an AI program do it: the MCP server](#let-an-ai-program-do-it-the-mcp-server)

> **NSF-Lens is a prototype, and writing is experimental.** Only change copies of databases, and check the result in Notes.

## Before you start

- Install `nsf-lens` and the extension for VS Code as described in the [installation guide](installation.md).
- Download the sample database [`orders.nsf`](tutorial/orders.nsf) and put it into a folder of its own, here `C:\Databases`. It has one form, one view and
  six orders. All names in it are invented.
- Notes is only needed to look at the result. Everything else works without it.

In Notes, the sample looks like this. The orders already have a due date, but neither the form nor the view shows it:

![The view Orders in Notes with the columns Number, Customer, Article, Status and Total](tutorial/notes-view-before.png)

## 1. Look at the design

1. Open the folder `C:\Databases` in VS Code.
2. Right-click `orders.nsf` in the explorer and choose **Open Notes Database as Folder**.

The database is now a folder with a text file for each form and view. Nothing is copied to the disk. The lock says that the files are read-only:

![VS Code shows orders.nsf as a folder; the form Order is open as text](tutorial/vscode-open.png)

A form is a text with sections. `styles` has the fonts, `text` what the form shows, with the fields in brackets, and `fields` the type of each field.
The [text format](design-text.md) has a page of its own.

## 2. Create a working copy

Right-click `orders.nsf` again and choose **Create Working Copy of a Notes Database**. This copies it to `orders.work.nsf` and opens the copy as a
second folder. Its files can be edited. The original stays as it is.

## 3. Change the form

Open `forms/Order.txt` below `orders.work.nsf`.

1. Give the two fonts names that say what they are for, and a new look. In the section `styles`, replace the lines of `f1` and `f2`:

   ```text
   font title: Segoe UI 20, bold, #1f4e79
   font label: Arial 10, dark blue
   ```

2. Use the new names in the section `text`: `{title}` instead of `{f1}`, and `{label}` instead of `{f2}`.

3. Add a line for the due date below that of the status, with a tab character behind `Due:`:

   ```text
   {label}Due:	{default}[Due]
   ```

4. The new field needs a type. In the section `fields`, begin a line with `Due: ` above `Total`. The editor suggests what fits; `Ctrl+Space` opens the list
   again:

   ![The editor suggests the types of fields for the new field Due](tutorial/vscode-suggest.png)

   The whole line is:

   ```text
   Due: date/time, editable
   ```

5. Save with `Ctrl+S`. This writes the form into the working copy.

![The changed form with the new styles and the field Due](tutorial/vscode-form.png)

## 4. Change the view

Open `views/Orders.txt` of the working copy.

1. Color every second row and the titles of the columns:

   ```text
   alternate rows: #eef4fa
   ```

   ```text
   font titles: sans-serif 10, bold, dark blue
   ```

2. Add two columns above `Total`. The first one shows a field, the second one a formula. The numbers in front do not matter, only the order of the lines:

   ```text
   column 5: Due "Due" (width 12)
   column 6: "Priority" (width 10)
       @If(Total >= 1000; "high"; "")
   ```

3. Give `Total` a sum and a currency:

   ```text
   column 5: Total "Total" (width 14, right, sum)
     numbers: currency, 2 decimals, thousands separators, currency "EUR", currency behind, currency with space
   ```

**If something is wrong,** it is underlined in red, and the list **Problems** shows the reason. Here, the last parenthesis of the formula is missing. A text with a
mistake is not saved, so the database stays intact:

![A formula without its last parenthesis is underlined, and the list Problems says that a parenthesis is expected](tutorial/vscode-mistake.png)

After saving, the columns have their new numbers, and the column with the formula has got a name, `$1`:

![The saved view with seven columns](tutorial/vscode-view.png)

## 5. Check the result in Notes and Designer

Open `orders.work.nsf` in Notes. The view has its new columns, colors and sum. Dates and numbers look as your computer has them:

![The changed view in Notes with due dates, priorities, amounts in EUR and their sum](tutorial/notes-view-after.png)

The form before and after:

![The form in Notes: at the left the old one, at the right the new one with a blue title and the due date](tutorial/notes-form.png)

These are normal design elements. Designer opens them as if they had been made there:

![The form Order in Designer with the new field Due](tutorial/designer-form.png)

![The column Priority in Designer with its formula](tutorial/designer-view.png)

**Close the database in Notes before you go on editing.** While it is open there, saving in VS Code is refused.

What exactly has changed? In a terminal:

```powershell
nsf-lens compare C:\Databases\orders.nsf C:\Databases\orders.work.nsf
```

```text
documents: 0 removed, 0 added, 0 changed, 6 the same
design: 0 removed, 0 added, 2 changed, 0 the same
~ 0x112  forms  Order
    …
    + {label}Due:    {default}[Due]
    …
    + Due: date/time, editable
~ 0x116  views  Orders
    …
access control list: the same
```

## 6. Take the changes over

If nobody has used the original in the meantime, the working copy can take its place. Keep a backup of the original.

If there are new documents in the original, only take over the changed elements. `write_design` is in the same ZIP file as `nsf-lens`. It writes the files that
you name into a new copy:

```powershell
nsf-lens design C:\Databases\orders.work.nsf C:\Databases\edited
```

```powershell
write_design C:\Databases\orders.nsf C:\Databases\orders-new.nsf C:\Databases\edited forms/Order.txt views/Orders.txt
```

`orders-new.nsf` has all present documents and the new design. Check it in Notes before you use it instead of `orders.nsf`.

- Files that you name replace the elements in any case, also if somebody else has changed these in the meantime.
- **A working copy has the same replica ID as the original.** Do not put both on a server or into the data directory of Notes, or they can replicate with each other.
- Changed LotusScript is compiled, and the program names what Notes has to [compile](usage.md#compile-lotusscript) instead. Agents have to be signed again before they run, which
  [`sign_design`](usage.md#sign-design-elements) does.

## The same with files and Git

Without VS Code, or to keep the history of a design, write it to files, edit them with any editor, and write them back:

1. Write the design and make a first commit:

   ```powershell
   nsf-lens design C:\Databases\orders.nsf C:\Databases\design
   ```

   ```powershell
   cd C:\Databases\design
   ```

   ```powershell
   git init
   ```

   ```powershell
   git config core.autocrlf false
   ```

   ```powershell
   git add -A
   ```

   ```powershell
   git commit -m "Design as it is"
   ```

   The setting `core.autocrlf` matters: if Git changes line ends, all files count as edited.

2. Edit the files. This adds a value to the status in `forms/Order.txt`, and `git diff` shows it:

   ```diff
        choice: in progress
        choice: shipped
   +    choice: returned
    Total: number, editable
   ```

   A new file becomes a new element, such as `views/Orders by customer.txt`:

   ```text
   title: Orders by customer

   ---- view ----
   alternate rows: #eef4fa

   ---- columns ----
   selection:
       SELECT Form = "Order"
   column 1: Customer "Customer" (width 24, ascending, category, twistie)
   column 2: Number "Number" (width 12, ascending)
   column 3: Total "Total" (width 14, right, sum)
   ```

3. Write everything that was edited into a new database. `new=add` allows new elements:

   ```powershell
   write_design C:\Databases\orders.nsf C:\Databases\orders-new.nsf C:\Databases\design new=add
   ```

   ```text
   112 forms/Order.txt
   1 element(s) changed
   122 Orders by customer is new
   written to C:\Databases\orders-new.nsf
   ```

## Let an AI program do it: the MCP server

`nsf-lens mcp` is a server for the [Model Context Protocol](https://modelcontextprotocol.io). With it, AI programs such as Claude Code can read Notes databases and, if
you allow it, change working copies. The AI program starts the server itself; it opens no network connection.

> What the AI program reads can be sent to the provider of the AI model. The server does not apply the access control list or reader fields. Only give it
> databases whose contents may go there.

### Set it up

In Claude Code, one command is enough. The folder at the end is all that the server can read:

```powershell
claude mcp add nsf-lens -- nsf-lens mcp C:\Databases
```

Many other programs have a file with such an entry:

```json
{
  "mcpServers": {
    "nsf-lens": { "command": "nsf-lens", "args": ["mcp", "C:\\Databases"] }
  }
}
```

If the program does not find `nsf-lens`, enter its full path as the command.

### Ask questions

Now ask in your own words. The AI program chooses the tools. The calls and results below are real ones for the sample; the wording of the answers differs from
program to program.

> **You:** Which orders above 500 are not shipped yet?

It calls `search_documents` with the formula `Form = "Order" & Status != "shipped" & Total > 500` and gets:

```text
3 found

Note	Number	Customer	Total	Due
0x8FE	2026-003	City Library	5400	2027-01-15
0x906	2026-005	Northwind Toys	760	2027-01-29
0x90A	2026-006	Old Town Bakery	899	2027-02-05
```

> **You:** I want to rename the field Status. Where is it used?

`search_design` looks into all forms, views, agents and scripts at once:

```text
4 found

forms/Order.txt:19: {f2}Status: {default}[Status]
forms/Order.txt:26: Status: choices, editable
forms/Order.txt:36: ---- field Status, default value (formula) ----
views/Orders.txt:24: column 4: Status "Status" (width 12)
```

More ideas:

- "Explain what this database does, and draw its forms and views as a diagram."
- "Which agents run on a schedule, and what do they change?"
- "Find all formulas with `@DbLookup` and list the views that they need."

### Let it change something

Without another option, the server only reads. To allow changes, set it up again with `--write`:

```powershell
claude mcp remove nsf-lens
```

```powershell
claude mcp add nsf-lens -- nsf-lens mcp C:\Databases --write
```

> **You:** Create a view with all orders that are not shipped, grouped by status, with the due date and the sum of the totals. Work in a working copy.

The program now goes the same way as you did in VS Code:

1. `create_working_copy` copies `orders.nsf` to `orders.work.nsf`. If there is one already from the first part of this tutorial, the program can go on with it.
2. `check_design_file` checks the text of the new view without writing it. Here it finds a missing quotation mark: `12:39-46: the end of the text is missing`.
3. `write_design_file` creates the view: `views/Open orders.txt was created`.
4. `read_view` shows the rows, so that the program can check its own work.

This is the text that it has written:

```text
title: Open orders

---- view ----
alternate rows: #eef4fa

---- styles ----
font default: sans-serif 10
font titles: sans-serif 10, bold, dark blue

---- columns ----
selection:
    SELECT Form = "Order" & Status != "shipped"
column 1: Status "Status" (width 14, ascending, category, twistie)
column 2: Due "Due" (width 12, ascending)
column 3: Customer "Customer" (width 24)
column 4: Article "Article" (width 24)
column 5: Total "Total" (width 14, right, sum)
  numbers: currency, 2 decimals, thousands separators, currency "EUR", currency behind, currency with space
```

And this is the new view in Notes:

![The new view Open orders in Notes, grouped by status with sums](tutorial/notes-open-orders.png)

**The original is safe.** The server only changes files with the ending `.work.nsf`. If the program tries to write to another one, it gets this answer:

```text
orders.nsf is not changed, as it is no working copy; create one with create_working_copy
```

Then check the result as in [step 5](#5-check-the-result-in-notes-and-designer) and [take it over](#6-take-the-changes-over).

## Where to go from here

| You want to | Read |
|---|---|
| change tables, buttons, images, actions or calendars | [Write edited design files](usage.md#write-edited-design-files) |
| know what each line of the text files means | [Text format of the design](design-text.md) |
| see all tools of the MCP server | [Use databases with AI programs](usage.md#use-databases-with-ai-programs) |
| export or change documents | [Export documents to edit them](usage.md#export-documents-to-edit-them) |
| know what does not work | [Limits when writing](usage.md#limits-when-writing) |
