# A small CRM from text files

A CRM for Notes with companies, contacts, activities and open tasks. It was built without Designer: each form, view and script is a text file, and
NSF-Lens writes them into the database.

![The companies in Notes, grouped by status, with the sum of the expected revenue](notes-companies.png)

![A company in Notes with its contacts and activities](notes-company.png)

| File | Contents |
|---|---|
| [`crm.nsf`](crm.nsf) | the finished CRM with sample data |
| [`crm-empty.nsf`](crm-empty.nsf) | an empty database to start with |
| [`design`](design) | the text files of the three forms, four views, the outline, the page, the frameset and the database properties |

All companies and people in the sample data are invented.

> **NSF-Lens is a prototype, and writing is experimental.** Only change copies of databases, and check the result in Notes.

## Try it

Open `crm.nsf` in Notes. It is not signed, so Notes can warn before it runs the script of the button "Mark as done". [Sign it](#sign-it) to avoid that.

## Build it in VS Code

You need `nsf-lens` and the extension, version 0.6.0 or later. The [installation guide](../installation.md) explains both, and the
[tutorial](../tutorial.md) shows the extension step by step.

1. Copy `crm-empty.nsf` into a folder of its own, and open this folder in VS Code.
2. Right-click `crm-empty.nsf` in the explorer and choose **Create Working Copy of a Notes Database**. The working copy opens as a folder.
3. Create the files of [`design`](design) in the folders with the same names, and save each one. Start with the forms `Contact` and `Activity` and the views, then
   the form `Company`, which shows two of the views. The outline, the page, the frameset and the properties come last.

## Build it with one command

`write_design` is in the same ZIP file as `nsf-lens`. It needs an export of the database, so the new files go into one. In a terminal in this folder:

```powershell
nsf-lens design crm-empty.nsf work
Copy-Item design\* work -Recurse -Force
write_design crm-empty.nsf crm-new.nsf work new=add
```

`crm-new.nsf` has the same design as `crm.nsf`, but no documents.

## Sign it

Notes checks who wrote the code. `sign_design` signs everything with your Notes ID. It is only in the ZIP file for Windows and needs an installed Notes client:

```powershell
sign_design crm.nsf crm-signed.nsf "notes=C:\Program Files\HCL\Notes"
```

It lists the elements and asks first. Only sign what you know: a signature lets the code run with your rights.

## Where to look

| File | Shows |
|---|---|
| [`forms/Contact.txt`](design/forms/Contact.txt) | styles, fields in a table, choices from a view, a check before saving |
| [`forms/Company.txt`](design/forms/Company.txt) | a header that stays visible, and embedded views that only show what belongs to the company |
| [`forms/Activity.txt`](design/forms/Activity.txt) | radio buttons, and lines that are only visible for tasks |
| [`views/Companies.txt`](design/views/Companies.txt) | categories and a column with totals |
| [`views/Open tasks.txt`](design/views/Open%20tasks.txt) | a button with LotusScript for the selected documents |
| [`framesets/CRM.txt`](design/framesets/CRM.txt) | the window with the menu on the left |

The [text format](../design-text.md) has a page of its own.
