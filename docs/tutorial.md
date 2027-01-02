# Tutorial: from Notes to VS Code and back

This tutorial changes a small Notes database without Designer: first by hand in Visual Studio Code, then with files and Git, and at the end with an AI
program. After each round, the result is opened in Notes. The first part takes about half an hour. The second one adds agents, scripts, buttons,
actions and a frameset.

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
- [Go further](#go-further)
  - [7. Show the other orders of the customer](#7-show-the-other-orders-of-the-customer)
  - [8. Add agents without code](#8-add-agents-without-code)
  - [9. Write a script](#9-write-a-script)
  - [10. Add buttons to the form](#10-add-buttons-to-the-form)
  - [11. Add actions to the form](#11-add-actions-to-the-form)
  - [12. Add actions to the view](#12-add-actions-to-the-view)
  - [13. Put the list and the order into one window](#13-put-the-list-and-the-order-into-one-window)
  - [14. Sign the design and try everything](#14-sign-the-design-and-try-everything)
  - [15. Take the new elements over](#15-take-the-new-elements-over)
- [The same with files and Git](#the-same-with-files-and-git)
- [Let an AI program do it: the MCP server](#let-an-ai-program-do-it-the-mcp-server)

> **NSF-Lens is a prototype, and writing is experimental.** Only change copies of databases, and check the result in Notes.

## Before you start

- Install `nsf-lens` and the extension for VS Code as described in the [installation guide](installation.md).
- Download the sample database [`orders.nsf`](tutorial/orders.nsf) and put it into a folder of its own, here `C:\Databases`. It has one form, one view and
  six orders. All names in it are invented.
- Notes is only needed to look at the result, and to sign the design in the second part. Everything else works without it.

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
  [`nsf-lens sign`](usage.md#sign-a-working-copy) does, or **Sign Notes Database** in Visual Studio Code.

## Go further

The second part adds a header area, a list inside of the form, agents, a script, buttons, actions and a frameset. It takes about an hour and goes on with the working copy of step 4.
If you do not have it any more, create a new one from the database with the changes.

> This part needs version 0.4.0 or later.

New elements begin as empty files: right-click a folder below `orders.work.nsf`, such as `views`, choose **New File…** and enter the name with its ending.
Write or paste the text and save.

## 7. Show the other orders of the customer

A new view is the source of the list. Create `views/Orders by customer.txt`:

```text
title: Orders by customer

---- view ----
alternate rows: #eef4fa

---- columns ----
selection:
    SELECT Form = "Order"
column 1: Customer "Customer" (width 24, ascending, category, twistie)
column 2: Number "Number" (width 12, ascending)
column 3: Article "Article" (width 24)
column 4: Status "Status" (width 12)
column 5: Total "Total" (width 14, right, sum)
```

Now change `forms/Order.txt`:

1. The lines down to the customer become the [header area](usage.md#header-area-of-forms), which stays at its place while people scroll. Add this line below that of
   the customer:

   ```text
   [end of header area]
   ```

   In the section `form`, say how it looks:

   ```text
   header area: as high as its contents, no scroll bars, border 2px, border color #1f4e79
   ```

2. Put the view below the total:

   ```text
   {label}All orders of this customer
   [view: Orders by customer]
   ```

3. Give it a size, in a section of its own behind `fields`:

   ```text
   ---- embedded elements ----
   view Orders by customer: 20cm wide, 4cm high
       border: solid 1px, #1f4e79
   ```

4. Without more, the list has the orders of all customers. This formula at the end of the file selects one category of the view:

   ```text
   ---- view Orders by customer, single category (formula) ----
   Customer
   ```

![The form with the header area and the embedded view](tutorial/vscode-form-more.png)

## 8. Add agents without code

An agent with simple actions is a `.txt` file. The first one is for the menu **Actions** and changes the selected orders. Create `agents/Mark as shipped.txt`:

```text
---- agent ----
enabled: yes
trigger: action menu selection
documents: selected documents

---- simple actions ----
set field "Status" to "shipped"
```

The second one would run each night on a server. It closes the orders that were shipped and not changed for 30 days. Create `agents/Close old orders.txt`:

```text
---- agent ----
enabled: yes
trigger: scheduled
schedule: every day at 06:00
runs on: "CN=Server/O=Acme"
documents: all documents

---- search ----
form "Order"
field "Status" contains "shipped"
modified before the last 30 days

---- simple actions ----
set field "Status" to "closed"
```

The editor suggests the options, conditions and actions here as well. [All of them](design-text.md#agents) are in the description of the text format:

![The editor suggests conditions with the date of the last change](tutorial/vscode-agent.png)

There is no server with this name, so nothing happens in this tutorial. In a real database, enter your own one.

## 9. Write a script

The last agent shows the total of each customer. Its class is in a script library, so that other scripts can use it too. Create the library first,
`script-libraries/Order tools.lss`:

```vb
Option Public
Option Declare

Class CustomerTotals
    Private totals List As Double

    Sub Add(customer As String, amount As Double)
        If IsElement(totals(customer)) Then
            totals(customer) = totals(customer) + amount
        Else
            totals(customer) = amount
        End If
    End Sub

    Function Report() As String
        ForAll amount In totals
            Report = Report & ListTag(amount) & ": " & Format$(amount, "#,##0.00") & " EUR" & Chr$(10)
        End ForAll
    End Function
End Class
```

Then create `agents/Totals by customer.lss`:

```vb
Option Public
Option Declare
Use "Order tools"

Sub Initialize
    Dim session As New NotesSession
    Dim totals As New CustomerTotals
    Dim orders As NotesDocumentCollection
    Dim order As NotesDocument
    Dim customer As String
    Set orders = session.CurrentDatabase.Search({Form = "Order"}, Nothing, 0)
    Set order = orders.GetFirstDocument()
    While Not order Is Nothing
        customer = order.GetItemValue("Customer")(0)
        Call totals.Add(customer, CDbl(order.GetItemValue("Total")(0)))
        Set order = orders.GetNextDocument(order)
    Wend
    MsgBox totals.Report(), 64, "Totals by customer"
End Sub
```

LotusScript is checked while you type, also against your own libraries. Here, the name of the method is wrong:

![The wrong name of a method is underlined, and the list Problems says that the class has no such member](tutorial/vscode-script.png)

**Notes is not needed to compile it.** That happens when you save. If the program cannot compile a script, the status bar says why; the script is saved anyway, and
[Notes can compile it](usage.md#compile-lotusscript).

After saving, there is also a file `Totals by customer.txt`. It says what starts the agent: a new one is in the menu **Actions**.

## 10. Add buttons to the form

A button in the text is a name in brackets, and the section `buttons` says how it looks. Its code is a formula or LotusScript. The form gets one of each.

1. In the section `text`, add the names of the buttons behind the fields for the date and the total:

   ```text
   {label}Due:	{default}[Due] [In two weeks]
   {label}Total:	{default}[Total] [Customer total]
   ```

2. Add this section in front of `embedded elements`:

   ```text
   ---- buttons ----
   In two weeks: as wide as its label, rounded
       background: #eef4fa
   Customer total: as wide as its label, rounded
       background: #eef4fa
   ```

3. The first button enters a date with a **formula**. Add it at the end of the file:

   ```text
   ---- button In two weeks, click (formula) ----
   @If(@IsDocBeingEdited;
       @SetField("Due"; @Adjust(@Today; 0; 0; 14; 0; 0; 0));
       @Prompt([Ok]; "Order"; "Choose Edit first."))
   ```

4. The second one adds up all orders of the customer with **LotusScript**. It finds them in the view of step 7:

   ```text
   ---- button Customer total (LotusScript) ----
   Option Declare

   Sub Click(Source As Button)
       Dim workspace As New NotesUIWorkspace
       Dim session As New NotesSession
       Dim view As NotesView
       Dim orders As NotesDocumentCollection
       Dim order As NotesDocument
       Dim customer As String
       Dim total As Double
       customer = workspace.CurrentDocument.FieldGetText("Customer")
       Set view = session.CurrentDatabase.GetView("Orders by customer")
       Set orders = view.GetAllDocumentsByKey(customer, True)
       Set order = orders.GetFirstDocument()
       While Not order Is Nothing
           total = total + CDbl(order.GetItemValue("Total")(0))
           Set order = orders.GetNextDocument(order)
       Wend
       MsgBox orders.Count & " orders, " & Format$(total, "#,##0.00") & " EUR", 64, customer
   End Sub
   ```

A script for a button is always `Sub Click(Source As Button)`. After saving, there is also a procedure `BindEvents` above it. The program adds it, as it connects the button with
the script; leave it as it is.

## 11. Add actions to the form

Actions are the buttons of the bar above the form. They are in the menu **Actions**, too. Add this section to `forms/Order.txt`, in front of the first formula:

```text
---- actions ----
bar background: #f0f4fa
bar border: solid 0px 0px 1px 0px, #1f4e79
button font: Segoe UI 9, dark blue
button arrows: yes
action 1: "Edit" (edit, hidden when editing)
action 2: "Save and close" (hidden when reading)
action 3: "Status\In progress" (hidden when reading)
action 4: "Status\Shipped" (hidden when reading)
action 5: "Status\-" (hidden when reading, separator)
action 6: "Status\Next step" (hidden when reading)
action 7: "Copy order"
```

- The number does not matter, only the order of the lines.
- **A backslash makes a menu:** the four actions with `Status\` are the entries of the menu `Status`, and `separator` is the line in it.
- `edit` is a command of Notes and needs no code. All other ones have a section with their title.
- `hidden when reading` only shows an action while the order is edited.
- Save when the code below is there as well: an action without its code cannot be written.

![The form in VS Code with the sections for buttons and actions](tutorial/vscode-buttons.png)

These are the **formulas**, at the end of the file:

```text
---- action Save and close, click (formula) ----
@Command([FileSave]);
@Command([FileCloseWindow])

---- action Status\In progress, click (formula) ----
@SetField("Status"; "in progress")

---- action Status\Shipped, click (formula) ----
@SetField("Status"; "shipped")
```

An entry of a menu can also have **LotusScript**. This one sets the status that comes next:

```text
---- action Status\Next step (LotusScript) ----
Option Declare

Sub Click(Source As Button)
    Dim workspace As New NotesUIWorkspace
    Dim order As NotesUIDocument
    Set order = workspace.CurrentDocument
    Select Case order.FieldGetText("Status")
    Case "new"
        Call order.FieldSetText("Status", "in progress")
    Case "in progress"
        Call order.FieldSetText("Status", "shipped")
    Case Else
        MsgBox "This order is already shipped.", 64, "Order"
    End Select
End Sub
```

The last action opens a copy of the order, with an empty number and the status `new`:

```text
---- action Copy order (LotusScript) ----
Option Declare

Sub Click(Source As Button)
    Dim workspace As New NotesUIWorkspace
    Dim session As New NotesSession
    Dim order As NotesDocument
    Dim copy As NotesDocument
    Set order = workspace.CurrentDocument.Document
    Set copy = session.CurrentDatabase.CreateDocument()
    Call order.CopyAllItems(copy, True)
    Call copy.ReplaceItemValue("Number", "")
    Call copy.ReplaceItemValue("Status", "new")
    Call workspace.EditDocument(True, copy)
End Sub
```

## 12. Add actions to the view

Views have the same section. Add it to `views/Orders.txt`, below the columns, and the code of the actions behind it:

```text
---- actions ----
bar background: #f0f4fa
bar border: solid 0px 0px 1px 0px, #1f4e79
button font: Segoe UI 9, dark blue
button arrows: yes
action 1: "New order"
action 2: "Selected orders\Mark as shipped"
action 3: "Selected orders\Due later..."
action 4: "Total of the selection"
```

The editor suggests the properties of an action when you type `(` behind its title:

![The editor suggests the properties of an action](tutorial/vscode-action-suggest.png)

Two actions have a **formula**. The second one runs the agent of step 8:

```text
---- action New order, click (formula) ----
@Command([Compose]; "Order")

---- action Selected orders\Mark as shipped, click (formula) ----
@Command([RunAgent]; "Mark as shipped")
```

> A formula such as `FIELD Status := "shipped"` in an action of a view only changes the order at the cursor, even if several are selected. An agent or a script changes all of
> them.

The other two have **LotusScript**. `UnprocessedDocuments` are the selected orders. The first script asks for a number of days and moves the date of each one:

```text
---- action Selected orders\Due later... (LotusScript) ----
Option Declare

Sub Click(Source As Button)
    Dim workspace As New NotesUIWorkspace
    Dim session As New NotesSession
    Dim orders As NotesDocumentCollection
    Dim order As NotesDocument
    Dim due As NotesDateTime
    Dim days As String
    days = InputBox$("How many days later?", "Due", "7")
    If Not IsNumeric(days) Then Exit Sub
    Set orders = session.CurrentDatabase.UnprocessedDocuments
    Set order = orders.GetFirstDocument()
    While Not order Is Nothing
        If IsDate(order.GetItemValue("Due")(0)) Then
            Set due = order.GetFirstItem("Due").DateTimeValue
            Call due.AdjustDay(CInt(days))
            Call order.ReplaceItemValue("Due", due)
            Call order.Save(True, False)
        End If
        Set order = orders.GetNextDocument(order)
    Wend
    Call workspace.ViewRefresh()
End Sub
```

The second one uses the script library of step 9, so it only needs a few lines:

```text
---- action Total of the selection (LotusScript) ----
Option Declare
Use "Order tools"

Sub Click(Source As Button)
    Dim session As New NotesSession
    Dim totals As New CustomerTotals
    Dim orders As NotesDocumentCollection
    Dim order As NotesDocument
    Dim customer As String
    Set orders = session.CurrentDatabase.UnprocessedDocuments
    Set order = orders.GetFirstDocument()
    While Not order Is Nothing
        customer = order.GetItemValue("Customer")(0)
        Call totals.Add(customer, CDbl(order.GetItemValue("Total")(0)))
        Set order = orders.GetNextDocument(order)
    Wend
    MsgBox totals.Report(), 64, orders.Count & " orders selected"
End Sub
```

## 13. Put the list and the order into one window

A frameset shows several elements at once. Create `framesets/Order desk.txt`, with the view at the top and the opened order below it:

```text
---- frames ----
rows 45% *, border 3px, border color #1f4e79
    frame List, view "Orders", links open in Details
    frame Details

---- window title (formula) ----
"Order desk"
```

`links open in Details` says where Notes shows the order that is selected in the view.

## 14. Sign the design and try everything

Notes only runs agents that are signed, and it warns before it runs the code of buttons and actions without a known signature. `sign_design` signs all of them with your Notes ID. It is in the ZIP file for Windows and needs an installed Notes client:

```powershell
sign_design C:\Databases\orders.work.nsf C:\Databases\orders-signed.nsf "notes=C:\Program Files\HCL\Notes"
```

It lists the elements and asks before it signs them. **A signature lets the code run with your rights,** so only sign what you know. If your ID has a password, Notes asks
for it.

In Visual Studio Code, **Sign Notes Database** in the menu of a working copy does the same without a new file.

Then open `orders-signed.nsf` in Notes:

1. In the sample, each customer has only one order. Open the first one and choose **Copy order**. Enter a number such as `2026-007`, another article and total, and
   click **In two weeks** for the date. After saving with Ctrl+S, the list shows both orders. If the window is small, the number and the customer stay at the top while you scroll.

2. Open the menu **Status** and choose **Next step**, and then **Save and close**. **Customer total** adds up both orders:

   ![The form in Notes with the open menu Status, two buttons and a list of two orders of the customer](tutorial/notes-order.png)

3. Select several orders in the view, and try the entries of the menu **Selected orders** and **Total of the selection**:

   ![The view in Notes with two selected orders and the open menu Selected orders](tutorial/notes-view-actions.png)

4. **Actions > Totals by customer** runs the script. The two orders are added up:

   ![The message box of the script with the totals of six customers](tutorial/notes-totals.png)

5. To begin with the frameset, choose **File > Application > Properties**. On the tab with the rocket, select **Open designated Frameset** and the name `Order desk`. Close
   the database and open it again. The order that you click appears in the lower frame; a double click opens it in a window of its own:

   ![The frameset in Notes with the view at the top and the selected order below it](tutorial/notes-order-desk.png)

If something is wrong, go on in `orders.work.nsf` and sign it again into another file. The signed copy is only for trying.

## 15. Take the new elements over

As in [step 6](#6-take-the-changes-over), the working copy can take the place of the original. If there are new documents in the original, put the edited files into an
export of the original. Its `index.json` says which elements are there already, so it has to stay:

```powershell
nsf-lens design C:\Databases\orders.work.nsf C:\Databases\edited2
```

```powershell
nsf-lens design C:\Databases\orders.nsf C:\Databases\merged
```

```powershell
Copy-Item C:\Databases\edited2\* C:\Databases\merged -Recurse -Force -Exclude index.json
```

```powershell
write_design C:\Databases\orders.nsf C:\Databases\orders-new2.nsf C:\Databases\merged new=add
```

```text
112 forms/Order.txt
116 views/Orders.txt
Orders: column 5 is new: Due
Orders: column 6 is new: $1
2 element(s) changed
122 Order desk is new
126 Orders by customer is new
12E Close old orders is new
136 Mark as shipped is new
13E Totals by customer is new
142 Order tools is new
LotusScript compiled: Order, Orders, Totals by customer, Order tools
written to C:\Databases\orders-new2.nsf
```

Sign the result, so that Notes runs the agents and does not warn about the buttons and actions.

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
| change tables, images, calendars, or more of buttons and actions | [Write edited design files](usage.md#write-edited-design-files) |
| use a column or a field in several views or forms | [Shared columns](usage.md#shared-columns), [shared fields](usage.md#shared-fields) |
| build a navigation with an outline | [Outlines](design-text.md#outlines) |
| know what each line of the text files means | [Text format of the design](design-text.md) |
| see all tools of the MCP server | [Use databases with AI programs](usage.md#use-databases-with-ai-programs) |
| export or change documents | [Export documents to edit them](usage.md#export-documents-to-edit-them) |
| know what does not work | [Limits when writing](usage.md#limits-when-writing) |
