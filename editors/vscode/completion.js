'use strict';
// What fits at a place in the text of a design element or in a formula. This
// file does not need VS Code, so it can be tested without it.

const WORDS = require('./formula-words.json');
const { HELP, KEYWORDS } = require('./formula-help');
const { eventHeadings } = require('./javascript');

const HEADING = /^---- (.*) ----$/;
/** New fields can have these types, all but the last one with each kind. */
const TYPES = [
  'text',
  'number',
  'date/time',
  'names',
  'authors',
  'readers',
  'rich text',
  'choices',
  'password',
  'color',
  'time zone',
];
const KINDS = {
  editable: 'the user enters the value',
  computed: 'the formula "default value" calculates it',
  'computed for display': 'calculated, but not stored in the document',
  'computed when composed': 'calculated once, when the document is created',
};
const FORMULAS = {
  'default value': 'the first value, or the value of a computed field',
  'input translation': 'changes what the user entered, when saving',
  'input validation': '@Success, or @Failure with a message',
  choices: 'calculates the list, instead of lines with "choice"',
};
const each = (list, detail) => Object.fromEntries(list.map((name) => [name, detail]));
/** Properties of columns; only one of a group is possible. */
const COLUMN = [
  { ascending: 'sorted from A to Z', descending: 'sorted from Z to A' },
  { category: 'rows with the same value are below a heading; needs a sorting' },
  { 'click ascending': 'a click on the title sorts from A to Z' },
  { 'click descending': 'a click on the title sorts from Z to A' },
  { hidden: 'the column is not shown' },
  { 'responses only': 'only for response documents' },
  { 'separate values': 'a row for each value of a list; needs a sorting' },
  { right: 'aligned right', centered: 'aligned in the center' },
  {
    sum: 'the total',
    'average per child': 'the average of the rows below',
    'average per document': 'the average of all documents',
    'percent of all': 'the share of the total of the view',
    'percent of parent': 'the share of the total of the category',
  },
  { 'fixed width': 'the user cannot change the width' },
  { icons: 'the value is the number or the name of a picture' },
  { links: 'the value looks like a link' },
  { colors: 'the value is the color of the columns behind it' },
  { 'colors of the user': 'people can choose the colors' },
  { editable: 'the value can be changed in the view' },
  { twistie: 'a triangle, if there are rows below' },
  { 'no details': 'only in the rows of categories and totals' },
  { 'case sensitive': 'A and a are sorted as different letters' },
  { 'accent sensitive': 'letters with and without accents are different' },
  { 'sorting on demand': 'the index for a click is only built with the first click' },
  {
    'separated by spaces': 'several values',
    'separated by commas': 'several values',
    'separated by semicolons': 'several values',
    'separated by new lines': 'several values',
    'separated by blank lines': 'several values',
  },
  { 'title right': '', 'title centered': '' },
  { 'hidden title': 'only Designer shows the title' },
  { 'fills window': 'the column uses the width that is left' },
  { 'second row below': 'what does not fit begins below this column' },
  { 'wrapped if narrow': 'in a narrow window', 'hidden if narrow': 'in a narrow window' },
  { 'bottom of tile': 'if rows are tiles', 'not in tiles': 'if rows are tiles' },
  each(
    [2, 3, 4, 5, 6, 7, 8, 9].map((n) => `row ${n}`),
    'the line of the row that has the column',
  ),
  { 'hidden in Notes 5': 'later versions show it' },
];
/** Only for columns that sort the view. */
const FOR_SORTING = ['category', 'case sensitive', 'accent sensitive'];
/** The lines below a column, besides its formulas. */
const COLUMN_LINES = {
  font: 'a font of the section styles for the values',
  'title font': 'a font of the section styles for the title',
  numbers: 'how numbers look',
  dates: 'how dates and times look',
  names: 'how names of people look',
  'twistie image': 'an image for the twisties, such as "twistie.gif"',
  'click opens': 'a click on the title opens another view',
  'hidden when': 'a formula that hides the column',
};
/** How names of people look: what is shown, and where the online status is. */
const NAMES_OF_PEOPLE = [
  { 'a name': 'the value is the name of a person' },
  { 'online status': 'a mark beside the name' },
  { 'at the top': 'the mark in high rows', 'in the middle': '', 'at the bottom': '' },
];
const WITH_NAMES = ['names', 'authors', 'readers'];
const FROM_LISTS = ['choices', ...WITH_NAMES];
const SEVERAL = 'several values';
/** What a field can have in the lines below it, and for which types. */
const FIELD_LINES = {
  description: ['the help at the bottom of the window'],
  hint: ['what the field shows while it is empty'],
  options: ['such as several values, refresh on change'],
  'shown as': ['such as check boxes or a combo box', ['choices']],
  control: ['a control of the operating system, with its size'],
  'typed separators': ['between several values, when entering them', SEVERAL],
  'shown separator': ['between several values, when showing them', SEVERAL],
  numbers: ['how numbers look', ['number']],
  dates: ['how dates and times look', ['date/time']],
  'chosen from': ['a dialog with names or a view', FROM_LISTS],
  'tab order': ['the number of the field for the tab key'],
  'HTML id': ['for browsers'],
  'HTML class': ['for browsers'],
  'HTML style': ['for browsers'],
  'HTML title': ['for browsers'],
  'HTML attributes': ['for browsers, such as size="20"'],
  choice: ['one more choice of the list', ['choices']],
};
/** The options with the types of fields that can have them. */
const FIELD_OPTIONS = {
  [SEVERAL]: ['', ['text', 'number', 'date/time', ...FROM_LISTS]],
  'new values': ['users can enter values that are not in the list', FROM_LISTS],
  'initial focus': ['the cursor is here when the document opens'],
  'refresh on change': ['calculates all fields when another value is chosen', ['choices']],
  'refresh choices': ['calculates the choices when the document is refreshed', ['choices']],
  'calculated after validation': [''],
  'no button': ['without the button for the choices', FROM_LISTS],
  'no brackets': ['without the brackets around the field'],
  'only for editors': ['authors can only fill it in new documents'],
  signed: ['when saving in a section or mailing'],
  encrypted: ['with the keys of the document'],
  'tab leaves the field': ['the tab key goes to the next field'],
  'names while typing': ['looks names up while typing', FROM_LISTS],
  'names on refresh': ['looks names up when the document is refreshed', FROM_LISTS],
  'online status': ['shows who is online'],
  'exiting on change': ['runs the script "Exiting" when the value changes'],
  'applet in browsers': [''],
  'own control in browsers': [''],
  'stored as MIME': ['HTML instead of the own format', ['rich text']],
};
const FIELD_BORDERS = { 'inset border': '', 'single border': '', 'no border': '' };
const SHOWN_AS = [
  {
    'dialog list': '',
    'check boxes': '',
    'radio buttons': '',
    'combo box': '',
    'list box': '',
  },
  { '3 columns': 'or another number' },
  FIELD_BORDERS,
];
const CONTROL = [
  { '5cm wide': 'or another size', '50% wide': 'of the window', '20 characters wide': '' },
  { '1cm high': 'or another size' },
  { grows: 'with its contents', 'as high as the font': '' },
  { 'several lines': '' },
  { 'aligned with the text': '' },
  FIELD_BORDERS,
  { 'background white': 'or another color' },
];
const SEPARATORS = { comma: '', semicolon: '', 'new line': '', 'blank line': '', space: '' };
const CHOSEN_FROM = {
  'address book': '',
  'access control list': '',
  'view "Name", column 1': 'of this database; for another one, add database "file.nsf"',
};
const NUMBERS = [
  { general: '', fixed: 'with decimals', scientific: 'with an exponent', currency: '' },
  { '2 decimals': 'or another number from 0 to 15', 'any decimals': '' },
  { 'thousands separators': '' },
  { 'negative in parentheses': '' },
  { percent: '0.5 is 50%' },
  { bytes: 'with K, M or G' },
  { 'decimal sign ","': 'instead of that of the computer' },
  { 'thousands sign "."': 'instead of that of the computer' },
  { 'currency "EUR"': 'instead of that of the computer' },
  { 'currency behind': '' },
  { 'currency with space': '' },
];
const DATES = [
  {
    'year month day': '',
    'weekday month day year': '',
    'weekday month day': '',
    'month day': '',
    'year month': '',
    weekday: '',
    month: '',
    day: '',
    year: '',
    date: 'as the computer shows it',
  },
  {
    'hours minutes': '',
    'hours minutes seconds': '',
    'hours minutes seconds hundredths': '',
    hours: '',
    time: 'as the computer shows it',
  },
  { 'time zone if needed': '', 'time zone': 'always' },
  { 'today as a word': '' },
  { 'four-digit years': '' },
  { 'four-digit years if needed': 'not for years of this century' },
  { 'other years only': 'without the year if it is this one' },
  { '24 hours': '' },
  { 'Hijri calendar': '' },
  { 'format "www DD.MM.YYYY hh:mm"': 'own order and signs' },
];
const TYPEFACES = {
  Arial: '',
  Calibri: '',
  'Courier New': '',
  Georgia: '',
  'Segoe UI': '',
  Tahoma: '',
  'Times New Roman': '',
  Verdana: '',
  'sans-serif': 'what Notes calls Default Sans Serif',
  serif: 'what Notes calls Default Serif',
  monospace: 'what Notes calls Default Monospace',
  'user-interface': 'the typeface of the menus',
  multilingual: 'a typeface with the letters of many languages',
};
const COLORS = {
  ...each(['white', 'black', 'red', 'lime', 'blue', 'magenta', 'yellow', 'cyan'], 'color'),
  ...each(['dark red', 'green', 'dark blue', 'purple', 'olive', 'teal', 'gray'], 'color'),
  'light gray': 'color',
  '#': 'any other color, such as #336699',
};
const YES_NO = { yes: '', no: '' };
/** An image comes from a formula in the next lines. */
const FROM_FORMULA = 'from a formula below';
/** Options of views: what each means, and its values. The last one is the usual value. */
const VIEW = {
  'responses in a hierarchy': ['responses are below their documents', YES_NO, 'no'],
  background: ['the color behind the rows', COLORS, 'white'],
  'background image': ['an image of the database behind the rows, such as "back.gif"', { [FROM_FORMULA]: '' }, 'none'],
  'background repeat': [
    'how the image is shown',
    { once: '', vertically: '', horizontally: '', tiled: '', 'size to fit': '', centered: '' },
    'once',
  ],
  'alternate rows': ['the color of every second row', { none: '', ...COLORS }, 'none'],
  grid: [
    'lines between rows and columns, such as solid, gray',
    { none: '', 'solid, ': '', 'dashed, ': '', 'dotted, ': '', 'dashed and dotted, ': '' },
    'none',
  ],
  headings: ['how the titles look', { beveled: '', simple: '', flat: '', none: '' }, 'beveled'],
  'heading background': ['the color behind the titles', COLORS, 'white'],
  'heading lines': ['how many lines the titles have, 1 to 5', each(['1', '2', '3', '4', '5'], ''), '1'],
  'lines per row': [
    'how many lines a row can have, 1 to 9',
    each(['1', '2', '3', '4', '5', '6', '7', '8', '9'], ''),
    '1',
  ],
  'shrink rows': ['rows are only as high as their contents', YES_NO, 'no'],
  'row spacing': ['', each(['1', '1.25', '1.5', '1.75', '2'], ''), '1'],
  'extend last column': ['it uses the width of the window', YES_NO, 'no'],
  'unread marks': [
    '',
    {
      none: '',
      'documents only': 'not for categories and responses that are collapsed',
      standard: 'also for collapsed rows',
    },
    'none',
  ],
  'unread rows': [
    'color of the text, and bold if wanted',
    { ...COLORS, transparent: 'the colors of the columns' },
    'black',
  ],
  totals: ['the color of the totals', COLORS, 'black'],
  'selection margin': ['the space at the left for marks', YES_NO, 'yes'],
  margin: ['around the rows, such as 2px or 1px 2px 3px 4px from the top clockwise', {}, '0px'],
  'margin background': ['the color of the margin', COLORS, 'white'],
  'margin border': ['a line at the selection margin', YES_NO, 'yes'],
  'space below headings': ['such as 2px', {}, '0px'],
  collapsed: ['only the first level is shown when it is opened', YES_NO, 'no'],
  'opens at': ['', { 'last position': '', top: '', bottom: '' }, 'last position'],
  'on refresh': [
    'what happens when documents have changed',
    { 'show indicator': '', refresh: '', 'refresh from top': '', 'refresh from bottom': '' },
    'show indicator',
  ],
  'evaluate actions': ['formulas of actions run for each selected document', YES_NO, 'no'],
  'new documents': ['documents can be created in the rows of the view', YES_NO, 'no'],
  customizations: ['people can change width and order of the columns', YES_NO, 'yes'],
  'open in frame': [
    'a frame and its frameset',
    { '"Frame" in "Frameset"': 'such as "Content" in "Main"' },
    'none',
  ],
  'view switcher': ['', YES_NO, 'no'],
  navigator: ['', YES_NO, 'no'],
  'colored icons': ['icons have the color of the scheme', YES_NO, 'no'],
  'default view': ['the database opens with it, instead of the one that was it before', YES_NO, 'no'],
  'show in menu': ['it is in the menu View', YES_NO, 'no'],
  'default design': ['new views and folders look like it', YES_NO, 'no'],
  'public access': ['for people with access to public documents', YES_NO, 'no'],
  'empty categories': ['also those without documents that one may read', YES_NO, 'yes'],
  'unique keys': ['only one document for each value of the sorted columns', YES_NO, 'no'],
  'index refresh': [
    '',
    { 'after first use': '', automatic: '', manual: '', 'every 12 hours': 'or another number' },
    'after first use',
  ],
  'index discard': [
    '',
    { 'after 45 days': 'or another number of days or hours', 'after each use': '' },
    'after 45 days',
  ],
  'restricted initial build': ['only designers and managers can build the index first', YES_NO, 'no'],
  'log updates': ['in the transaction log of the server', YES_NO, 'no'],
};
const FORMATS = each(
  ['one day', 'two days', 'work week', 'one week', 'two weeks', 'one month', 'one year'],
  '',
);
/** The same for views that show their documents in a calendar. */
const CALENDAR = {
  formats: ['what people can switch to', FORMATS, 'all of them'],
  'first format': ['how it opens', { 'last used': 'by each person', ...FORMATS }, 'last used'],
  headings: ['', { tabs: 'for a day, a week and a month', plain: '', none: '' }, 'tabs'],
  'time slots': [
    'the hours of a day, such as 8:00 to 18:00, 60 minutes',
    { none: '', '8:00 to 18:00, 60 minutes': 'or other times' },
    '8:00 to 18:00, 60 minutes',
  ],
  'change time slots': ['people can choose others', YES_NO, 'no'],
  'time slot icons': ['', YES_NO, 'no'],
  'group times': ['entries at the same time are together', YES_NO, 'no'],
  'mark conflicts': ['entries at the same time have a mark', YES_NO, 'no'],
  'month heading': ['the name of the month', YES_NO, 'yes'],
  'today button': ['', YES_NO, 'yes'],
  'format button': ['', YES_NO, 'yes'],
  'day tab': ['', YES_NO, 'yes'],
  'week tab': ['', YES_NO, 'yes'],
  'month tab': ['', YES_NO, 'yes'],
  meetings: ['a tab for meetings', YES_NO, 'no'],
  trash: ['a tab for the trash', YES_NO, 'no'],
  'owner name': ['whose calendar it is', YES_NO, 'yes'],
  'large numbers': ['for the days', YES_NO, 'no'],
  'day separators': ['the color of the lines between days', COLORS, 'light gray'],
  today: ['the color of the present day', COLORS, 'red'],
  'busy times': ['the color', COLORS, 'light gray'],
  'day background': ['the color behind the dates', COLORS, 'white'],
  'other months background': ['the color of days of other months', COLORS, 'white'],
  'other months text': ['the color of dates of other months', COLORS, 'gray'],
  'grid background': ['the color behind the hours', COLORS, 'white'],
  'work hours background': ['the color of the time slots', COLORS, 'white'],
  'to do background': ['the color behind tasks', COLORS, 'white'],
  'heading background': ['the color behind the headings', COLORS, 'white'],
  'day font': ['for the dates; a font of the section styles', undefined, 'default'],
  'time slot font': ['a font of the section styles', undefined, 'default'],
  'heading font': ['a font of the section styles', undefined, 'default'],
  'one week font': ['for the dates of one week; a font of the section styles', undefined, 'default'],
};
const BACK_COLORS = { ...COLORS, 'system color': '', none: '' };
const PRINTED = {
  '"&W"': 'the title of the window',
  '"Page &P of &Q"': 'the number of the page and of all pages',
  '"&D &T"': 'the date and the time',
};
const PRINT_FONTS = { 'sans-serif 9': '', 'serif 9': '', 'monospace 9': '' };
/** The properties of forms, subforms and pages; the last part says which ones have them. */
const FORM_LINES = {
  type: ['', { document: '', response: '', 'response to response': '' }, 'document', 'forms'],
  'default form': [
    'for documents without a form of their own, instead of the one that was it before',
    YES_NO,
    'no',
    'forms',
  ],
  background: ['the color of the window', BACK_COLORS, 'white', 'forms pages help'],
  'background image': [
    'an image of the database, such as "back.gif"',
    { none: '', 'by a formula': 'it gets a section of its own' },
    'none',
    'forms pages help',
  ],
  'background repeat': [
    'how the image is shown',
    { tiled: '', once: '', vertically: '', horizontally: '', 'size to fit': '', centered: '' },
    'tiled',
    'forms pages help',
  ],
  'background override': ['people can choose another background', YES_NO, 'yes', 'forms'],
  'background in Designer': ['the image is also shown in Designer', YES_NO, 'yes', 'forms pages help'],
  'background with 16 colors': ['the image is also shown on such screens', YES_NO, 'yes', 'forms pages help'],
  'system theme': [
    'the look of the operating system',
    { 'as the database': '', ...YES_NO },
    'as the database',
    'forms pages',
  ],
  'create menu': [
    'where people find it',
    { yes: 'in the menu Create', 'other dialog': 'below Create - Other', no: '' },
    'yes',
    'forms',
  ],
  'search builder': ['it can be used to search by form', YES_NO, 'yes', 'forms'],
  'insert dialog': ['Designer offers it for forms', YES_NO, 'yes', 'subforms'],
  'new form dialog': ['Designer offers it for each new form', YES_NO, 'no', 'subforms'],
  'hidden in': [
    'where it cannot be used',
    { nothing: '', web: '', Notes: '', mobile: '' },
    'nothing',
    'forms subforms pages help',
  ],
  'inherit values': ['formulas use the values of the selected document', YES_NO, 'no', 'forms'],
  'inherit document': [
    'a new document has the selected one in a rich text field',
    { no: '' },
    'no',
    'forms',
  ],
  'open in edit mode': ['', YES_NO, 'no', 'forms'],
  'header area': [
    'above the line [end of header area] in the text; it stays when people scroll',
    {
      none: '',
      '100px high, no scroll bars, 3D border': 'as Designer makes it',
      '30% high, border 2px': 'its border can be moved',
      'as high as its contents, no scroll bars, fixed size': '',
      '100px high, no scroll bars, fixed size, border 1px, border color gray': '',
    },
    'none',
    'forms',
  ],
  'open in frame': [
    'a frame and its frameset',
    { none: '', '"Frame" in "Frameset"': 'such as "Content" in "Main"' },
    'none',
    'forms pages',
  ],
  launch: [
    'what a document opens at once',
    {
      nothing: '',
      'first attachment': '',
      'first document link': '',
      'first OLE object': '',
      URL: 'the address in the field URL',
    },
    'nothing',
    'forms',
  ],
  'context pane': [
    'what is shown below the document',
    { none: '', link: 'the document of the first link', parent: '' },
    'none',
    'forms',
  ],
  'focus on opening': ['the cursor is in the first field', YES_NO, 'yes', 'forms pages'],
  'focus with F6': ['', YES_NO, 'yes', 'forms pages'],
  'automatic refresh': ['fields are calculated while editing', YES_NO, 'no', 'forms'],
  'mail dialog on closing': ['', YES_NO, 'no', 'forms'],
  'automatic saving': ['drafts are saved from time to time', YES_NO, 'no', 'forms'],
  'sign documents': ['', YES_NO, 'no', 'forms'],
  'store form in documents': ['', YES_NO, 'no', 'forms'],
  anonymous: ['documents do not have the names of their editors', YES_NO, 'no', 'forms'],
  'field exchange': ['with OLE objects', YES_NO, 'yes', 'forms'],
  'field index': ['its fields are offered for formulas and searches', YES_NO, 'yes', 'forms subforms'],
  versions: [
    'what happens to changed documents',
    {
      none: '',
      'new become responses': '',
      'prior become responses': '',
      'new become siblings': '',
    },
    'none',
    'forms',
  ],
  'automatic versions': ['each time a document is saved', YES_NO, 'yes', 'forms'],
  conflicts: [
    'when two people save the same document',
    { create: '', merge: '', 'merge and do not create': '', 'do not create': '' },
    'create',
    'forms',
  ],
  'public access': [
    'for people with access to public documents',
    YES_NO,
    'no',
    'forms subforms pages help',
  ],
  'printing and copying': [
    'also forwarding',
    { yes: '', no: '', 'only send again': '' },
    'yes',
    'forms',
  ],
  'form for printing': ['"Include in Print" in Designer', YES_NO, 'no', 'forms'],
  'print header': [
    'above each page, with | between left, middle and right',
    { none: '', ...PRINTED },
    'none',
    'forms',
  ],
  'print header font': ['such as Arial 9, bold', PRINT_FONTS, 'sans-serif 9', 'forms'],
  'print footer': [
    'below each page, with | between left, middle and right',
    { none: '', ...PRINTED },
    'none',
    'forms',
  ],
  'print footer font': ['such as Arial 9, bold', PRINT_FONTS, 'sans-serif 9', 'forms'],
  'print header on first page': ['also the footer', YES_NO, 'yes', 'forms'],
  'render HTML in Notes': ['HTML in its text is shown as on the web', YES_NO, 'no', 'forms subforms pages help'],
  'treat as HTML': ['on the web, all of its text is HTML', YES_NO, 'no', 'forms pages'],
  'HTML for all fields': ['on the web, also for hidden fields', YES_NO, 'no', 'forms'],
  'unvisited links': ['the color', BACK_COLORS, 'blue', 'forms pages'],
  'active links': ['the color', BACK_COLORS, 'red', 'forms pages'],
  'visited links': ['the color', BACK_COLORS, 'purple', 'forms pages'],
};
const LOOK_OF_BORDERS = each(['solid', 'dotted', 'dashed', 'double', 'inset', 'outset', 'ridge', 'groove'], '');
const HEIGHT = { default: '', '30px': 'or another number', '5ex': 'in heights of a letter' };
/** The same for the bar with the actions. */
const BAR = {
  'bar background': ['the color behind the buttons', COLORS, 'white'],
  'bar image': [
    'behind the buttons, such as "back.gif", tiled',
    { none: '', '"name.gif"': 'an image of the database', 'by a formula': 'it gets a section of its own' },
    'none',
  ],
  'bar height': ['', HEIGHT, 'default'],
  'bar line': [
    'the line below the bar, such as single, black',
    { none: '', 'single, ': '', 'double, ': '', 'triple, ': '' },
    'none',
  ],
  'bar border': [
    'a style, one width or four from the top clockwise, and a color',
    {
      none: '',
      ...Object.fromEntries(Object.keys(LOOK_OF_BORDERS).map((name) => [`${name} 1px, `, ''])),
    },
    'none',
  ],
  'bar alignment': ['where the buttons begin', { left: '', right: '' }, 'left'],
  'button font': ['', undefined, 'sans-serif 9'],
  'button background': ['', { none: 'as the bar', system: 'as in Windows', ...COLORS }, 'none'],
  'button image': [
    'behind each button, such as "back.gif"',
    { none: '', '"name.gif"': 'an image of the database', 'by a formula': 'it gets a section of its own' },
    'none',
  ],
  'button borders': [
    '',
    { 'on hover': 'below the mouse pointer', always: '', never: '', 'Notes style': '' },
    'on hover',
  ],
  'button height': ['', { default: '', '20px': 'or another number', minimum: '', 'as the image': '' }, 'default'],
  'button width': ['', { default: '', 'as the image': '' }, 'default'],
  'button margin': ['the space between buttons', { default: '', '4px': 'or another number' }, 'default'],
  'button inner margin': ['the space around the text', { '4px': 'or another number' }, '0px'],
  'button text': ['', { left: '', center: '', right: '' }, 'left'],
  'button arrows': ['menus always show their arrow', YES_NO, 'no'],
  'usual right-click commands': ['those of Notes come before the own ones', YES_NO, 'yes'],
  'applet in browsers': ['the bar is a Java applet there', YES_NO, 'no'],
};
/** Second values of options. */
const SECOND = {
  'hidden in': { web: '', Notes: '', mobile: '' },
  grid: COLORS,
  'unread rows': { bold: '' },
  'bar line': COLORS,
  'bar border': COLORS,
  'bar image': {
    ...each(['as it is', 'once', 'tiled', 'tiled horizontally', 'tiled vertically'], ''),
    ...each(['tiled from the center', 'resized', 'centered'], ''),
  },
};
/** The first part is how wide a button is. */
const BUTTON_WIDTHS = {
  'at most 5cm wide': 'as wide as its label up to this; more lines are possible',
  'at least 5cm wide': '',
  '5cm wide': 'always; or another size',
  '20 characters wide': 'or another number',
  'as wide as its label': '',
};
/** Properties of buttons; only one of a group is possible. */
const BUTTON = [
  BUTTON_WIDTHS,
  { '1 line': '', '2 lines': 'or another number' },
  { 'no wrapping': 'the label has one line' },
  { rounded: 'the corners', square: 'the corners' },
  { 'right to left': '' },
  { OK: 'closes a dialog', cancel: 'closes a dialog', help: '' },
  { default: 'the enter key presses it' },
];
/** The lines below a button. */
const BUTTON_LINES = {
  label: 'if it is not the name of the button',
  font: 'usually sans-serif 10',
  background: 'the color behind the label',
  ...each(['HTML id', 'HTML class', 'HTML style', 'HTML title', 'HTML name'], 'for browsers'),
  'HTML attributes': 'for browsers, such as tabindex="1"',
};
/** The look of images; only one of a group is possible. */
const IMAGE = [
  { '5cm wide': 'or another size, together with a height' },
  { '2cm high': 'or another size, together with a width' },
  { left: 'the text is at its right', right: 'the text is at its left', around: 'the text is at both sides' },
  { top: 'in the line of text', middle: '', bottom: '', baseline: '' },
];
/** The lines below an image, with some values. */
const IMAGE_LINES = {
  resource: ['the name of the image resource, if it is not that of the image', {}],
  'alternate text': ['for those who do not see the image', {}],
  caption: ['a text at the image', {}],
  'caption place': ['usually below', { below: '', center: 'on the image' }],
  'caption font': ['usually sans-serif 9', {}],
  ...each(['HTML id', 'HTML class', 'HTML style', 'HTML title', 'HTML attributes', 'HTML name'], ['for browsers', {}]),
};
const FRAMES = ['solid', 'double', 'inset', 'outset', 'ridge', 'groove', 'dotted', 'dashed'];
const USUAL_SIZE = [{ 'usual size': '' }];
/** What the icon of a link leads to. */
const ICONS = {
  'document "': 'its universal ID, and behind it: in view "…"',
  'view "': 'its universal ID',
  'database ': 'its replica ID, such as 85255F6B:005A8AFA',
};
/** The look of embedded elements; only one of a group is possible. */
const EMBEDDED = {
  'date picker': [
    { '8cm wide': 'or another size', '100% wide': 'of the window', 'as wide as the window': '', 'usual size': '' },
    { '5cm high': 'or another size', 'as high as the window': '' },
    { proportional: 'the text has the size of the element' },
  ],
  editor: [
    { '100% wide': 'of the window', '8cm wide': 'or another size' },
    { '5cm high': 'or another size', 'as high as the window': '' },
    { scrollbars: 'usually none', 'thin scrollbars': '' },
    { 'without action bar': 'that of the form' },
  ],
  'file upload': USUAL_SIZE,
  'folder pane': USUAL_SIZE,
  navigator: USUAL_SIZE,
  'group scheduler': [],
  'link icon': [ICONS],
  view: [
    { '100% wide': 'of the window', '8cm wide': 'or another size' },
    { '5cm high': 'or another size', 'as high as the window': '' },
    { scrollbars: 'usually none', 'thin scrollbars': '' },
    { 'no header': 'without the titles of the columns' },
    { 'action bar': 'the one of the view' },
    { 'selection margin': 'at the left' },
    { 'not the margin of the view': 'its own option counts' },
    { 'selection follows the mouse': '' },
    { transparent: 'without the background of the view' },
    { 'entries as links': 'on the web' },
    { 'only the current thread': '' },
    { 'calendar entries summarized': '' },
    { 'latest first': '' },
  ],
  outline: [
    { '100% wide': 'of the window', '6cm wide': 'or another size', 'as wide as its contents': '', '20 characters wide': '' },
    { '5cm high': 'or another size', 'as high as its contents': '', 'as high as the window': '' },
    { flat: 'only one level at a time' },
    { horizontal: 'the entries are next to each other' },
    { 'no twisties': 'nothing to open entries with' },
    { 'twisties of the system': '' },
    { 'no scrollbars': '' },
    { 'contents of views': 'views and folders are opened in it' },
    { 'unread marks of folders': '' },
    { 'unread marks of folders kept': '' },
    { 'one font': 'that of the top level' },
    { 'one background': '' },
  ],
};
/** The words for one of the three kinds of entries of an outline. */
const outlineLevel = (level) => ({
  [`${level} font`]: ['usually sans-serif 10', {}],
  ...(level === 'title' ? {} : { [`${level} selected`]: ['the color of the text of a selected entry', COLORS] }),
  [`${level} under the mouse`]: ['the color of the text', COLORS],
  [`${level} background`]: ['usually none', { none: '', ...COLORS }],
  ...(level === 'title' ? {} : { [`${level} background selected`]: ['', { none: '', ...COLORS }] }),
  [`${level} background under the mouse`]: ['', { none: '', ...COLORS }],
  [`${level} background image`]: ['the name of an image resource', {}],
  [`${level} entry`]: ['its height and place', { 'as high as its contents': '', '0.8cm high': 'or another size' }],
  [`${level} label`]: ['the place of the text', PLACES],
  [`${level} image`]: ['the place of the image', PLACES],
});
const PLACES = Object.fromEntries(
  ['top left', 'top', 'top right', 'left', 'middle', 'right', 'bottom left', 'bottom', 'bottom right'].map((p) => [p, '']),
);
/** The lines below embedded elements, with some values. */
const EMBEDDED_LINES = {
  'date picker': {
    'target frame': ['the frame with the calendar', {}],
    font: ['usually sans-serif 10', {}],
    'header color': ['usually none', { none: '', ...COLORS }],
    background: ['usually none', { none: '', ...COLORS }],
    border: ['usually none', each(FRAMES.map((name) => `${name} 1px`), '')],
  },
  editor: {
    name: ['the target frame of the view whose documents it shows', {}],
    border: ['usually none', each(FRAMES.map((name) => `${name} 1px`), '')],
    element: ['the name of the form, if brackets cannot have it', {}],
  },
  'file upload': each(['HTML id', 'HTML class', 'HTML style', 'HTML title', 'HTML attributes'], ['for browsers', {}]),
  'folder pane': { font: ['usually sans-serif 10', {}] },
  navigator: {
    database: [
      'usually this one; the replica ID of another one, or',
      { 'mail file': 'that of each user', 'address book': '', subscriptions: '' },
    ],
    element: ['the name of the navigator, if brackets cannot have it', {}],
  },
  'group scheduler': {},
  'link icon': {
    comment: ['a hint that Notes shows', {}],
    server: ['where the database is', {}],
    anchor: ['the place in the document', {}],
    'target frame': ['where it opens', {}],
  },
  view: {
    'target frame': ['where a click opens a document', {}],
    'double click frame': ['where a double click opens it', {}],
    'on the web': ['usually HTML', { HTML: '', applet: 'an old Java applet', 'as in the view': 'its own option' }],
    'lines on the web': ['how many documents', { 30: '' }],
    name: ['for formulas and scripts', {}],
    border: ['usually none', each(FRAMES.map((name) => `${name} 1px`), '')],
    element: ['the name of the view, if brackets cannot have it', {}],
  },
  outline: {
    'target frame': ['where the entries open', {}],
    name: ['for formulas and scripts', {}],
    'root entry': ['only the entries below this one', {}],
    opened: ['usually as saved', { 'as saved': '', all: '', 'first level': '', none: '' }],
    title: ['usually none', { none: '', simple: '', hierarchical: '' }],
    'twistie image': ['the name of an image resource', {}],
    'image label': ['a text for all images', {}],
    'column width': ['between entries that are next to each other', { '3cm': 'or another size' }],
    'on the web': ['usually HTML', { HTML: '', applet: 'an old Java applet' }],
    background: ['usually none', { none: '', ...COLORS }],
    'background image': ['the name of an image resource', {}],
    ...outlineLevel('title'),
    ...outlineLevel('top level'),
    ...outlineLevel('sublevel'),
    border: ['usually none', each(FRAMES.map((name) => `${name} 1px`), '')],
    element: ['the name of the outline, if brackets cannot have it', {}],
  },
};
/** What a frame shows or an entry of an outline opens, with the names that are known. */
const OPENS = {
  view: ['a view', 'views'],
  folder: ['a folder', 'views'],
  form: ['a form with a new document', 'forms'],
  page: ['a page', 'pages'],
  frameset: ['a frameset', 'framesets'],
  navigator: ['a navigator'],
  URL: ['an address'],
};
/** What a link leads to. */
const TARGETS = {
  ...Object.fromEntries(Object.entries(OPENS).map(([name, [detail]]) => [`link to ${name} "`, detail])),
  'link to document "': 'its universal ID, and behind it: in view "…"',
  'link to database ': 'its replica ID, such as 85255F6B:005A8AFA',
  'link to URL from a formula': 'it needs a section value (formula)',
  'link to page from a formula': 'it needs a section value (formula)',
  'link to element from a formula': 'another one calculates the kind',
};
/** The kinds and looks of hotspots; only one of a group is possible. */
const HOTSPOT = [
  {
    action: 'it needs a section with its formula or script',
    'pop-up on click': 'it needs a line text:',
    'pop-up on mouse over': 'it needs a line text:',
    'pop-up on click from a formula': 'it needs a section value (formula)',
    'pop-up on mouse over from a formula': 'it needs a section value (formula)',
    ...TARGETS,
  },
  { 'with a border': '' },
  { highlighted: 'only a pop-up' },
];
/** What the text gets, with the line in the list. */
const NEW_HOTSPOTS = {
  link: ['opens an address or an element', 'link to URL "https://www.example.com"'],
  'pop-up': ['shows a text', 'pop-up on click\n    text: Text'],
  'action hotspot': ['a text with a formula or script; it needs a section for it', 'action'],
};
/** The state and the title of sections; only one of a group is possible. */
const SECTION = [
  { collapsed: 'only the title', expanded: 'with the contents' },
  { 'title from a formula': 'it needs a section title (formula)' },
];
const STATES = { expanded: '', collapsed: '' };
/** The lines below sections, with some values. */
const SECTION_LINES = {
  title: ['its text', {}],
  'title font': ['usually sans-serif 10', {}],
  border: [
    'around the title, and its color; usually none',
    each(
      [
        'single line',
        'double line',
        'triple line',
        'two lines',
        'shadow',
        'window title',
        'gradient',
        'tab',
        'diagonal tab',
      ].map((name) => `${name}, teal`),
      '',
    ),
  ],
  'when reading': ['what happens by itself', STATES],
  'when editing': ['what happens by itself', STATES],
  'when printing': ['what happens by itself', STATES],
  'in the preview': ['what happens by itself', STATES],
  'title when expanded': ['', { hidden: '' }],
  'preview only': ['it is a section only in the preview', { yes: '' }],
};
/** The lines below hotspots. */
const HOTSPOT_LINES = {
  text: 'one line of the text of a pop-up',
  frame: 'the frame that shows the target',
  'HTML id': 'only without a name of its own',
  'HTML class': 'for style sheets',
  'HTML style': '',
  'HTML title': 'a hint in browsers',
  'HTML attributes': '',
};
/** How the image in a background is repeated. */
const REPEATED = { tiled: '', 'tiled vertically': '', 'tiled horizontally': '', resized: '' };
/** The look of horizontal rules. */
const RULE = [
  { '50% wide': 'of the window', '5cm wide': 'or another size' },
  { '0.1cm high': 'or another size' },
  { ...COLORS, 'red to blue': 'from the left to the right' },
  { flat: 'without a shadow' },
];
const LINE_WIDTHS = { 'no lines': '', 'lines 2px': 'or for each side: lines 1px 2px 1px 2px' };
/** The look of the cells of tables; only one of a group is possible. */
const CELL = [
  Object.fromEntries(Object.entries(COLORS).map(([color, detail]) => [`background ${color}`, detail])),
  LINE_WIDTHS,
  { 'centered vertically': '', bottom: 'the contents are at the bottom' },
  {
    'image "back.gif"': 'an image of the database behind the contents',
    ...each(['image "back.gif" once', 'image "back.gif" tiled', 'image "back.gif" centered'], ''),
    ...each(['image "back.gif" tiled vertically', 'image "back.gif" tiled horizontally'], ''),
    'image "back.gif" resized': '',
  },
  { 'column header': 'for screen readers' },
  { 'row header': 'for screen readers' },
  each(
    ['left to right', 'rolling', 'top to bottom', 'wipe', 'boxes', 'explode', 'dissolve'].map(
      (name) => `transition ${name}`,
    ),
    'if the rows are shown one by one',
  ),
];
/** The first part of a table is how wide it is. */
const TABLE = [
  {
    'fixed width': 'the columns are as wide as it says below',
    'fixed width at the center': '',
    'fixed width at the right': '',
    'between the margins': 'columns can have percent',
    'as wide as the window': 'columns can have percent',
  },
  {
    tabs: 'a row for each tab',
    ...each(['tabs at the left', 'tabs at the bottom', 'tabs at the right'], ''),
    'tabs by a field': 'a field has the name of the row; needs an HTML id',
    captions: 'a click on its title opens a row',
    'row by a field': 'a field has the name of the row; needs an HTML id',
    'next row by a click': '',
    'next row by time': 'see the line row time',
    'next row by time once': 'when the document is opened',
    'next row by a click with transition': '',
  },
  { 'tabs of equal width': '' },
  { 'text around it': '' },
  { 'spacing of Notes 4': '' },
];
const PATTERNS = [
  'every second row',
  'every second column',
  'left column and top row',
  'left column',
  'right column and top row',
  'right column',
  'top row',
];
/** The lines below a table, with some values. */
const TABLE_LINES = {
  columns: ['the width of each', { '3cm, 25%, 75%': 'also fitted 3cm: as wide as the contents' }],
  'row height': ['at least', { '1cm': 'or another height' }],
  'row spacing': ['', { '0.2cm': 'or another distance' }],
  'column spacing': ['', { '0.2cm': 'or another distance' }],
  lines: ['color and style', { ...COLORS, ridge: '', groove: '' }],
  background: [
    'of all cells without their own',
    { ...COLORS, ...each(PATTERNS.map((name) => `${name} #e5e5e5, others white`), '') },
  ],
  frame: [
    'around the table',
    { ...each(FRAMES.map((name) => `${name} 1px`), ''), 'solid 1px, gray, shadow 12px, inside 3px, outside 3px': '' },
  ],
  'row time': ['until the next row', { '2s': 'or other seconds' }],
  'first tab': ['its distance from the edge', { '10px': 'or another number' }],
  'tab font': ['usually sans-serif 10', {}],
  'row 1 label': ['the text of its tab; or another row', {}],
  'row 1 name': ['for the field that shows it; or another row', {}],
  'HTML id': ['for browsers, and the field with the name of the row', {}],
  ...each(['HTML class', 'HTML style', 'HTML title', 'HTML attributes'], ['for browsers', {}]),
  'cell 1,1 HTML id': ['row and column; also HTML class and others', {}],
};
/** What Notes does without a formula or a script. */
const COMMANDS = {
  categorize: '',
  edit: '',
  send: '',
  forward: '',
  'move to a folder': '',
  'remove from a folder': '',
  open: '',
  'open in a new window': '',
  print: '',
  delete: '',
  cut: '',
  copy: '',
  'copy as a link': '',
  'copy as a table': '',
  paste: '',
  'mark as read': '',
  'mark as unread': '',
  'show properties': '',
  'add a bookmark': '',
};
/** Properties of actions; only one of a group is possible. */
const ACTION = [
  each(Object.keys(COMMANDS), 'a command of Notes; needs no formula'),
  {
    'icon ': 'the number of an icon of Notes',
    'image "name.gif"': 'an image of the database',
    'image by a formula': 'it needs a section for the formula',
  },
  { 'not in the bar': '' },
  { 'not in the menu': 'the menu Actions of Notes' },
  { 'in the right-click menu': '' },
  { 'only the icon': 'the button has no text' },
  { 'icon at the right': 'behind the text' },
  { 'right aligned': 'at the right end of the bar' },
  { 'split button': 'a menu with a button of its own' },
  { 'hidden when reading': '' },
  { 'hidden when editing': '' },
  { 'hidden in the preview': '' },
  { 'hidden when editing in the preview': '' },
  { 'hidden in Notes': '' },
  { 'hidden on the web': '' },
  { 'hidden on mobile devices': '' },
  { 'opens in "name"': 'the frame for the result' },
  {
    checkbox: 'with a mark if the formula "value" is true',
    separator: 'a line in a menu',
  },
  { 'attributes "text"': 'for the HTML of the button' },
  { 'hide formula switched off': 'it is kept, but does not count' },
];
/** Formulas that an action can have. */
const ACTION_FORMULAS = {
  click: 'what happens with a click',
  'hide when': 'the action is not shown if this is true',
  label: 'calculates the text of the button',
  'parent label': 'calculates the text of the menu',
  value: '"1" sets the mark of a checkbox',
};
/** Properties of the database, as the options of views. */
const PROPERTIES = {
  title: ['up to 96 characters', {}, 'needed'],
  categories: ['for the catalog, with commas between them', {}, 'none'],
  type: [
    '',
    {
      standard: '',
      library: '',
      directory: 'the address book of a server',
      'light directory': '',
      'personal journal': '',
      'multi-database search': '',
      portfolio: '',
      'mail file': '',
      mailbox: '',
      subscriptions: '',
    },
    'standard',
  ],
  'template name': ['the database is a template with this name', {}, 'none'],
  'advanced template': ['', YES_NO, 'no'],
  'single copy template': ['', YES_NO, 'no'],
  'copy profile documents': ['a new database from this template also gets them', YES_NO, 'no'],
  'inherits from template': ['its design is replaced by that of this template', {}, 'none'],
  'refresh design on admin server only': ['', YES_NO, 'no'],
  'open in Notes': [
    'what people see first',
    {
      'last view': 'the one that was open the last time',
      'about document': '',
      'frameset "': '',
      'page "': 'at the place of the navigator',
      'navigator "': '',
      'XPage "': '',
      'composite application': '',
      'first attachment of the about document': '',
      'first link of the about document': '',
    },
    'last view',
  ],
  'restore last view': ['as the person left it', YES_NO, 'no'],
  'about document': [
    'when it is shown',
    { 'first time': 'the database is opened', 'when changed': 'and the first time', never: '' },
    'first time',
  ],
  'preview pane': [
    'where it is',
    { bottom: '', 'bottom right': 'only below the view', right: '' },
    'bottom',
  ],
  'XPages run on the server': ['if the database is on one', YES_NO, 'no'],
  'open in browsers': [
    'what people see first',
    {
      'as in Notes': '',
      'about document': '',
      'frameset "': '',
      'page "': '',
      'navigator "': '',
      'XPage "': '',
      'first document in view "': '',
      'first link of the about document': '',
    },
    'as in Notes',
  ],
  'open by URL': ['', YES_NO, 'yes'],
  'SSL required': ['', YES_NO, 'no'],
  'JavaScript in pages': ['the server makes pages with JavaScript', YES_NO, 'yes'],
  'enhanced HTML': ['the server makes newer HTML', YES_NO, 'no'],
  'Client Application Access': ['the database can be opened with it', YES_NO, 'yes'],
  'Domino data service': [
    'what programs can read with it',
    { never: '', views: '', 'views and documents': '' },
    'never',
  ],
  'theme for XPages': ['', {}, 'none'],
  'operating system theme': ['', YES_NO, 'no'],
  'list in catalog': ['', YES_NO, 'yes'],
  'show in open dialog': ['', YES_NO, 'yes'],
  'multi-database index': ['it is part of searches in several databases', YES_NO, 'no'],
  'background agents': ['they can run', YES_NO, 'yes'],
  'stored forms': ['documents can have a form in them', YES_NO, 'yes'],
  'images last': ['they are loaded after the text', YES_NO, 'no'],
  'document locking': ['', YES_NO, 'no'],
  'design locking': ['', YES_NO, 'no'],
  'external connections': ['with Domino Enterprise Connection Services', YES_NO, 'no'],
  'export of views': ['people can export the data of views', YES_NO, 'yes'],
  multilingual: ['', YES_NO, 'no'],
  'default language': ['such as de or de-AT', {}, 'none'],
  'default sort order': ['a language, such as de', {}, 'none'],
  'Unicode sorting': ['', YES_NO, 'no'],
  'unread marks': ['', YES_NO, 'yes'],
  'modified documents unread': ['', YES_NO, 'yes'],
  'replicate unread marks': ['', { never: '', 'clustered servers': '', 'all servers': '' }, 'never'],
  'soft deletions': ['deleted documents are in the trash first', YES_NO, 'no'],
  'undelete within': ['such as 48 hours', { '48 hours': 'or another number' }, '48 hours'],
  'transaction logging': ['', YES_NO, 'yes'],
  'overwrite free space': ['deleted data cannot be read any more', YES_NO, 'yes'],
  'last access times': ['', YES_NO, 'no'],
  'response hierarchy': ['for @AllChildren and @AllDescendants', YES_NO, 'yes'],
  'response thread history': ['', YES_NO, 'no'],
  'track replies and forwards': ['', YES_NO, 'no'],
  'optimized document table': ['faster updates of views that select a form', YES_NO, 'no'],
  'headline monitoring': ['', YES_NO, 'yes'],
  'simple search': ['searches without a full-text index', YES_NO, 'yes'],
  'Solr search': ['', YES_NO, 'no'],
  'automatic view updates': ['', YES_NO, 'yes'],
  'out of office service': ['', YES_NO, 'no'],
  'entries in $Revisions': ['a number', { unlimited: 'or a number' }, 'unlimited'],
  'entries in $UpdatedBy': ['a number', { unlimited: 'or a number' }, 'unlimited'],
  'compress design': ['', YES_NO, 'no'],
  'compress documents': ['', YES_NO, 'no'],
  'LZ1 for attachments': ['', YES_NO, 'no'],
  DAOS: ['large files are stored outside of the database', YES_NO, 'no'],
  replication: ['', { yes: '', no: 'switched off for now', never: '' }, 'yes'],
  'replication priority': ['for schedules that go by it', { low: '', medium: '', high: '' }, 'medium'],
  'send deletions': ['other replicas delete the same documents', YES_NO, 'yes'],
  'send title': ['other replicas get the title and categories', YES_NO, 'yes'],
  'send local security': ['other replicas get the setting for encryption', YES_NO, 'no'],
  'receive deletions': ['documents that were deleted in others are deleted here', YES_NO, 'yes'],
  'shorten documents': ['without attachments, and with a part of the text', YES_NO, 'no'],
  'purge interval': [
    'deletion stubs that are older are removed, every third of this time',
    { '90 days': 'or another number' },
    '90 days',
  ],
  'remove old documents': ['Notes deletes those not changed within the purge interval', YES_NO, 'no'],
  'ignore changes before the purge interval': ['so that deleted documents do not come back', YES_NO, 'no'],
};

/** The sections behind the properties of the database, as the options of views. */
const OF_DATABASE = {
  replication: {
    computer: ['which one gets the documents', { any: 'or the name of a server or person' }, 'any'],
    from: ['the server they come from', { any: 'or the name of a server' }, 'any'],
    views: ['only the documents in these', {}, 'all'],
    formula: ['only the documents it selects', { 'SELECT ': '' }, 'all'],
    elements: [
      'what is replicated at all',
      {
        documents: '',
        design: '',
        agents: '',
        'access control list': '',
        'replication rules': '',
        none: '',
      },
      'all but the rules',
    ],
    fields: ['only these fields of the documents', {}, 'all'],
  },
  archiving: {
    schedule: ['when Notes archives by itself', { '12:00 on Monday': '' }, 'never'],
    'delete documents with responses': ['also if some responses stay', YES_NO, 'no'],
    log: ['a database that lists what was archived', { '"archive\\l_log.nsf"': '' }, 'none'],
    'links in log': ['to the archived documents', YES_NO, 'no'],
  },
  'archive criteria': {
    name: ['', {}, 'needed'],
    enabled: ['', YES_NO, 'no'],
    documents: [
      'which ones',
      {
        'not modified for 12 months': 'or days, years',
        'older than 2 years': 'by the date of creation',
        'expired for 5 days': 'they were marked so in Notes',
        'selected by hand': '',
      },
      'needed',
    ],
    views: ['only the documents in these', {}, 'all'],
    archive: [
      'the database for the copies',
      { nothing: 'the documents are only deleted', '"archive\\a_old.nsf"': '' },
      'a name by Notes',
    ],
    keep: ['what stays of the documents', { nothing: '', summary: '', 'summary and 40 KB': '' }, 'nothing'],
  },
};
const DATABASE_HEADINGS = {
  replication: ['which documents and elements a replica gets', 'computer: any\nfrom: any\n'],
  archiving: ['when and how documents are archived', ''],
  'archive criteria': ['which documents are archived', 'name: '],
};
const WEEK = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];

/** Options of agents, as those of views. */
const AGENT = {
  enabled: ['whether it runs', YES_NO, 'yes'],
  trigger: [
    'what starts it',
    {
      scheduled: 'at some times, see schedule',
      'action menu selection': 'a person, in the menu Actions',
      'agent list selection': 'other agents and formulas; it is not in the menu',
      'before new mail arrives': '',
      'after new mail has arrived': '',
      'documents are created or modified': '',
      'documents are pasted': '',
      'server start': '',
    },
    'action menu selection',
  ],
  schedule: [
    'when it runs',
    {
      'every 30 minutes': 'or another number of minutes or hours',
      'every hour': '',
      'every 2 hours, from 08:00 to 17:00': 'only between these times',
      'every day at 01:00': '',
      'every Monday at 01:00': 'or another day of the week',
      'every month on day 1 at 01:00': '',
      never: 'only when other agents start it',
    },
    'needed for the trigger scheduled',
  ],
  weekends: ['whether it runs on Saturday and Sunday', YES_NO, 'yes'],
  'first day': ['such as 2027-01-31', {}, 'at once'],
  'last day': ['such as 2027-12-31', {}, 'without an end'],
  'runs on': [
    'a server, or a user for an agent that runs in the client',
    { 'any server': '', 'choose when enabled': 'Notes asks for it', '"CN=Server/O=Org"': 'a name' },
    'needed for the trigger scheduled',
  ],
  documents: [
    'which documents it gets',
    {
      'all documents': 'in the database',
      'new and modified documents since the last run': '',
      'selected documents': '',
      'all documents in the view': '',
      'unread documents in the view': '',
      none: 'it finds them itself',
    },
    'selected documents in the menu, else all documents',
  ],
  formula: [
    'what a formula does with its documents',
    { 'modifies documents': '', 'creates documents': 'copies with the changes', 'selects documents': 'in the view' },
    'modifies documents',
  ],
  'store highlights': ['words that were found are marked in the documents', YES_NO, 'no'],
  'background thread': ['people can go on working in the client', YES_NO, 'no'],
  'in search bar menu': ['', YES_NO, 'no'],
  'run as web user': ['with the rights of the person in the browser', YES_NO, 'no'],
  'run on behalf of': ['a name, whose rights the agent has', { '"CN=Name/O=Org"': '' }, 'who signed it'],
  'remote debugging': ['', YES_NO, 'no'],
  'restricted operations': [
    'such as files and the network',
    { 'not allowed': '', allowed: '', 'allowed with full administration rights': '' },
    'not allowed',
  ],
  'public access': ['people without access can start it, too', YES_NO, 'no'],
  'user activation': ['people who are no designers can enable it', YES_NO, 'no'],
  private: ['it belongs to one user, who signs it', YES_NO, 'no'],
  profile: ['people can choose documents with a profile', YES_NO, 'no'],
};
/** The conditions for documents. */
const CONDITIONS = {
  'field "Status" contains "open"': 'the text of a field',
  'field "Status" does not contain "open"': '',
  'author contains "CN=Name"': '',
  'author does not contain "CN=Name"': '',
  'form "Name"': 'or several, with commas in between',
  'like form "Name"': 'with values of fields in lines below it',
  'folder "Name"': 'the documents in a folder or view',
  'all of the words "a", "b"': '',
  'any of the words "a", "b"': '',
  'text " OR "': 'between two conditions; without it, all have to be true',
  ...each(
    ['created', 'modified'].flatMap((what) =>
      [
        'on 2027-01-31',
        'not on 2027-01-31',
        'after 2027-01-31',
        'before 2027-01-31',
        'between 2027-01-01 and 2027-01-31',
        'not between 2027-01-01 and 2027-01-31',
        'in the last 7 days',
        'in the next 7 days',
        'before the last 7 days',
        'after the next 7 days',
      ].map((when) => `${what} ${when}`),
    ),
    '',
  ),
};
const OF_MAIL = {
  to: ['who gets it, between quotes', '"'],
  cc: ['between quotes', '"'],
  bcc: ['between quotes', '"'],
  subject: ['between quotes', '"'],
  'to formula': ['a formula in the lines below', undefined],
  'cc formula': ['a formula in the lines below', undefined],
  'bcc formula': ['a formula in the lines below', undefined],
  'subject formula': ['a formula in the lines below', undefined],
  body: ['the text in the lines below', undefined],
};
const CLICK_ACTIONS = 'simple actions for the click, without a formula or script';
/** The simple actions, with the lines that they can have below them. */
const SIMPLE = {
  'set field "Status" to "open"': ['a new value'],
  'append to field "Status" "open"': ['one more value'],
  'modify fields by form "Name"': ['several fields, in lines such as "Status": "open" below it'],
  'copy to database "a.nsf"': ['or with a server: "a.nsf" on "Server/Org"'],
  'copy to folder "Name"': [''],
  'move to folder "Name"': [''],
  'remove from folder "Name"': [''],
  'delete from database': [''],
  'mark document read': [''],
  'mark document unread': [''],
  'run agent "Name"': [''],
  'run formula': ['the formula is in the lines below'],
  'run formula, creates documents': ['the formula is in the lines below'],
  'run formula, selects documents': ['the formula is in the lines below'],
  'reply to sender': ['', 'reply'],
  'reply to all': ['', 'reply'],
  'send document': ['as a mail; it needs the field SendTo'],
  'send mail message': ['', 'mail'],
  'send newsletter summary': ['a mail with links to several documents', 'newsletter'],
};
const BELOW = {
  reply: {
    body: OF_MAIL.body,
    'include document': ['', 'yes'],
    'once per person': ['', 'yes'],
    'also to mail from agents': ['', 'yes'],
  },
  mail: { ...OF_MAIL, 'include document': ['', 'yes'], 'include link': ['', 'yes'] },
  newsletter: {
    ...OF_MAIL,
    view: ['whose columns the summary has', '"'],
    'include summary': ['', 'yes'],
    'at least': ['how many documents there have to be', '5 documents'],
  },
};
const AGENT_SECTIONS = {
  agent: 'what starts the agent, and on which documents it runs',
  search: 'conditions for the documents',
  'simple actions': 'what it does, without a formula or script',
};
/** The first lines, with the kinds of elements that have them. Lines with names can be there several times. */
const NO_ALIAS = ['shared-fields', 'shared-actions', 'help', 'database-script'];
const NO_COMMENT = ['shared-actions', 'help', 'database-script'];
const HEAD = {
  title: ['the name', (kind) => !['shared-actions', 'help', 'database-script'].includes(kind)],
  alias: ['another name, one in each line; formulas use the last one', (kind) => !NO_ALIAS.includes(kind)],
  comment: ['what it is for', (kind) => !NO_COMMENT.includes(kind)],
  language: ['such as de or de-AT; elements with other languages can have the same name', () => true],
  'who may create documents': ['a user, group or [role]; all others cannot', (kind) => kind === 'forms'],
  'who may read documents': ['a user, group or [role], for new documents', (kind) => kind === 'forms'],
  'who may use it': [
    'a user, group or [role]; it is not shown to others',
    (kind) => ['agents', 'folders', 'views'].includes(kind),
  ],
  'protected from refresh': ['whether it stays as it is when the design is refreshed', () => true],
  'inherits from template': ['the template that it comes from, if it is another one than that of the database', () => true],
};
/** For elements; others are possible as well. */
const LANGUAGES = {
  da: 'Danish',
  de: 'German',
  en: 'English',
  es: 'Spanish',
  fi: 'Finnish',
  fr: 'French',
  it: 'Italian',
  ja: 'Japanese',
  ko: 'Korean',
  nl: 'Dutch',
  no: 'Norwegian',
  pl: 'Polish',
  pt: 'Portuguese',
  'pt-BR': 'Portuguese (Brazil)',
  sv: 'Swedish',
  'zh-CN': 'Chinese (simplified)',
  'zh-TW': 'Chinese (traditional)',
};
const HEAD_LISTS = ['alias', 'who may create documents', 'who may read documents', 'who may use it'];

const WHILE = { 'query open': 'before it opens', 'post open': 'after it was opened', 'query close': 'before it closes' };
const RECALC = { 'query recalc': 'before F9 calculates it', 'post recalc': 'after F9 calculated it' };
const OF_WINDOW = {
  'window title': 'the title of the window',
  'help request': 'what the help key F1 does',
  'HTML head': 'for the head of the page in browsers',
  'HTML body': 'attributes for the body of the page in browsers',
};
const HELP_REQUEST = { 'help request': OF_WINDOW['help request'] };
const LOADED = { load: 'after it was loaded', unload: 'when it is closed' };
const OF_DOCUMENTS = {
  ...WHILE,
  'query mode change': 'before a change between reading and editing',
  'post mode change': 'after a change between reading and editing',
  ...RECALC,
  'query save': 'before the document is saved',
  'post save': 'after the document was saved',
  'query send': 'before the document is sent',
  'post send': 'after the document was sent',
  ...LOADED,
};
const OF_VIEW = {
  form: 'the name of the form that opens a document',
  ...HELP_REQUEST,
  ...WHILE,
  'region double click': 'a double click on a time in a calendar',
  'query open document': 'before a document opens',
  'query recalc': 'before the view is refreshed',
  'query add to folder': 'before documents get into a folder',
  'query paste': 'before documents are pasted',
  'post paste': 'after documents were pasted',
  'query drag drop': 'before an entry of a calendar is moved',
  'post drag drop': 'after an entry of a calendar was moved',
  'query entry resize': 'before an entry of a calendar gets another length',
  'post entry resize': 'after an entry of a calendar got another length',
};
/** Formulas of an element as a whole. */
const EVENT_FORMULAS = {
  forms: {
    ...OF_WINDOW,
    'web query open': 'an agent for browsers, before the page is sent, as in @Command([ToolsRunMacro]; "A")',
    'web query save': 'an agent for browsers, before the document is saved',
    ...OF_DOCUMENTS,
    submit: 'before the document is saved, too',
  },
  subforms: { ...HELP_REQUEST, ...OF_DOCUMENTS },
  pages: { ...OF_WINDOW, ...WHILE, ...RECALC, ...LOADED },
  views: OF_VIEW,
  folders: OF_VIEW,
  'database-script': {
    ...WHILE,
    'query document delete': 'before documents are marked as deleted',
    'post document delete': 'after documents were deleted',
    'query document undelete': 'before the mark is taken away again',
    'query drag drop': 'before documents are moved into a folder',
    'post drag drop': 'after documents were moved into a folder',
    'query drop to archive': 'before documents are moved into an archive',
    'post drop to archive': 'after documents were moved into an archive',
  },
};
/** The sections in front of those with formulas and scripts, for new elements. */
const FIRST_SECTIONS = {
  forms: { form: 'the properties', styles: 'fonts and paragraphs', text: 'what is in the form' },
  subforms: { subform: 'the properties', styles: 'fonts and paragraphs', text: 'what is in the subform' },
  pages: { page: 'the properties', styles: 'fonts and paragraphs', text: 'what is in the page' },
  help: { help: 'the properties', styles: 'fonts and paragraphs', text: 'what is in the document' },
  views: { view: 'the properties', styles: 'the fonts', columns: 'the selection and the columns' },
  folders: { view: 'the properties', styles: 'the fonts', columns: 'the selection and the columns' },
};

const WITH_ACTIONS = ['forms', 'subforms', 'pages', 'views', 'folders', 'shared-actions'];
/** Properties of fonts and paragraphs; only one of a group is possible. */
const FONT = [
  { bold: '' },
  { italic: '' },
  { underlined: '' },
  { 'struck through': '' },
  { superscript: 'small and high', subscript: 'small and low' },
  {
    ...each(['white', 'red', 'lime', 'blue', 'magenta', 'yellow', 'cyan', 'dark red'], 'color'),
    ...each(['green', 'dark blue', 'purple', 'olive', 'teal', 'gray', 'light gray'], 'color'),
    'system color': 'the color of texts in Windows',
    '#': 'any other color, such as #336699',
  },
];
const PARAGRAPH = [
  { centered: '', 'right aligned': '', justified: '', 'no line breaks': 'long lines go on' },
  { 'left ': 'the margin, such as left 3cm or left 10%; without it 2.54cm' },
  { 'first line ': 'the margin of the first line' },
  { 'right ': 'the right margin, such as right 2cm or right 90%' },
  { 'line spacing ': '1.5 or 2' },
  { 'space before ': '1.5 or 2; 1 is no space' },
  { 'space after ': '1.5 or 2; 1 is no space' },
  { 'tabs ': 'such as tabs 3cm / right 6cm / decimal 9cm / centered 12cm' },
  {
    bullets: 'a list',
    circles: 'a list',
    squares: 'a list',
    numbers: 'a list with 1, 2, 3',
    'letters A': 'a list with A, B, C',
    'letters a': 'a list with a, b, c',
    'Roman numbers I': 'a list with I, II, III',
    'Roman numbers i': 'a list with i, ii, iii',
    'empty boxes': 'a list',
    'checked boxes': 'a list',
  },
  { 'new page': 'printed at the top of a page' },
  { 'keep with next': 'printed on the page of the next paragraph' },
  { 'keep together': 'printed on one page' },
  { 'hidden when reading': '' },
  { 'hidden when editing': '' },
  { 'hidden when printing': '' },
  { 'hidden when copying': '' },
  { 'hidden in the preview': '' },
  { 'hidden when editing in the preview': '' },
  { 'hidden in Notes': '' },
  { 'hidden on the web': '' },
  { 'hidden on mobile devices': '' },
  { 'hidden when embedded': '' },
  { 'hidden by a formula': 'it needs a section with the name of this style' },
  { 'right to left': '' },
];
const STATEMENTS = {
  SELECT: 'the documents for which this is true',
  FIELD: 'FIELD name := value stores a value in the document',
  DEFAULT: 'DEFAULT name := value is used if the document has no such field',
  ENVIRONMENT: 'ENVIRONMENT name := value stores a value in notes.ini',
  REM: 'REM "text"; is a remark',
};
/** Arguments with the name of something in the database, counted from 0. */
const NAMED = {
  DBLOOKUP: { 2: 'views', 4: 'fields' },
  DBCOLUMN: { 2: 'views' },
  GETFIELD: { 0: 'fields' },
  SETFIELD: { 0: 'fields' },
  GETDOCFIELD: { 1: 'fields' },
  SETDOCFIELD: { 1: 'fields' },
  GETPROFILEFIELD: { 0: 'forms', 1: 'fields' },
  SETPROFILEFIELD: { 0: 'forms', 1: 'fields' },
  DIALOGBOX: { 0: 'forms' },
};
/** The same for commands. */
const NAMED_BY_COMMAND = {
  COMPOSE: 'forms',
  EDITPROFILE: 'forms',
  EDITPROFILEDOCUMENT: 'forms',
  SWITCHFORM: 'forms',
  VIEWSWITCHFORM: 'forms',
  OPENVIEW: 'views',
  SWITCHVIEW: 'views',
  VIEWCHANGE: 'views',
  FILEOPENDATABASE: 'views',
  FOLDER: 'views',
  FOLDERDOCUMENTS: 'views',
  TOOLSRUNMACRO: 'agents',
  RUNAGENT: 'agents',
  OPENPAGE: 'pages',
  OPENFRAMESET: 'framesets',
  EDITGOTOFIELD: 'fields',
};

/** How a formula is read up to the cursor: where it is, and in which calls. */
function scan(text) {
  const calls = [];
  let i = 0;
  while (i < text.length) {
    const rest = text.slice(i);
    const remark = /^REM\s*(?=["{])/i.exec(rest);
    const isRemark = remark && !/[\p{L}\d_$@]$/u.test(text.slice(0, i));
    const at = isRemark ? i + remark[0].length : i;
    const sign = text[at];
    if (sign === '"' || sign === '{') {
      const end = endOfText(text, at);
      if (end < 0) {
        return { calls, inside: isRemark ? 'remark' : 'text', from: at + 1 };
      }
      i = end;
    } else if (sign === '[' && !/[\p{L}\d_$)]$/u.test(text.slice(0, at))) {
      // Behind a name, it is the number of a value.
      const end = text.indexOf(']', at);
      if (end < 0) {
        return { calls, inside: 'keyword', from: at + 1 };
      }
      const call = calls[calls.length - 1];
      if (call && call.argument === 0 && !call.keyword) {
        call.keyword = text.slice(at + 1, end).trim();
      }
      i = end + 1;
    } else if (sign === '(') {
      const name = /@([\p{L}\d]+)\s*$/u.exec(text.slice(0, at));
      calls.push({ name: name ? name[1] : '', argument: 0 });
      i = at + 1;
    } else {
      if (sign === ')') {
        calls.pop();
      } else if (sign === ';' && calls.length > 0) {
        calls[calls.length - 1].argument += 1;
      }
      i = at + 1;
    }
  }
  const word = /@?[\p{L}\d_$.]*$/u.exec(text)[0];
  return { calls, inside: 'code', from: text.length - word.length };
}

/** After the closing mark, or -1. */
function endOfText(text, start) {
  if (text[start] === '{') {
    return text.indexOf('}', start) + 1 || -1;
  }
  for (let i = start + 1; i < text.length; i++) {
    if (text[i] === '\\') {
      i += 1;
    } else if (text[i] === '"') {
      return i + 1;
    }
  }
  return -1;
}

/** The sections of a text, with their first line after the heading. */
function sectionsOf(lines) {
  const sections = [];
  lines.forEach((line, number) => {
    const heading = HEADING.exec(line);
    if (heading) {
      sections.push({ name: heading[1], first: number + 1, end: lines.length });
      if (sections.length > 1) {
        sections[sections.length - 2].end = number;
      }
    }
  });
  return sections;
}

/** The fields that the text of a form lists. */
function fieldsOf(lines) {
  const section = sectionsOf(lines).find((s) => s.name === 'fields');
  const found = section ? lines.slice(section.first, section.end) : [];
  return found.flatMap((line) => {
    const match = /^(\S.*?): (.*)$/.exec(line);
    return match ? [{ name: match[1], kind: match[2] }] : [];
  });
}

/** The buttons that the text of a form or page lists. A name can have a colon, too. */
function buttonsOf(lines) {
  const section = sectionsOf(lines).find((s) => s.name === 'buttons');
  const found = section ? lines.slice(section.first, section.end) : [];
  return found.flatMap((line) => {
    const match = /^(\S.*?):$/.exec(line) || /^(\S.*): (.*)$/.exec(line);
    return match ? [{ name: match[1], look: match[2] || '' }] : [];
  });
}

/** The fonts, paragraph styles and looks of cells that the text of a form lists. */
function stylesOf(lines) {
  const section = sectionsOf(lines).find((s) => s.name === 'styles');
  const found = section ? lines.slice(section.first, section.end) : [];
  return found.flatMap((line) => {
    const match = /^(font|paragraph|cell) ([^\s:]+): *(.*)$/.exec(line);
    return match ? [{ kind: match[1], name: match[2], look: match[3] }] : [];
  });
}

/** Paragraph styles that need a formula for hiding: each one, and all together. */
function stylesWithoutFormula(lines, sections) {
  const named = sections.flatMap(({ name }) => {
    const match = /^paragraph (.+), hide when \(formula\)$/.exec(name);
    return match ? match[1].split(',').map((style) => style.trim()) : [];
  });
  const styles = stylesOf(lines).filter(
    ({ kind, name, look }) =>
      kind === 'paragraph' && /(^|, *)hidden by a formula *(,|$)/.test(look) && !named.includes(name),
  );
  const open = styles.map((style) => style.name);
  return open.length > 1 ? [...open, open.join(', ')] : open;
}

/** The actions that the text lists, without the copies of shared ones. */
function actionsOf(lines, kind) {
  const section = sectionsOf(lines).find((s) => s.name === 'actions');
  const found = section ? lines.slice(section.first, section.end) : [];
  return found.flatMap((line) => {
    const match = /^action \d+: "(.*?)"(?: \((.*)\))?$/.exec(line);
    const parts = match ? partsOf(match[2] || '').map((part) => part.trim()) : [];
    const isCopy = kind !== 'shared-actions' && parts.some((part) => part.startsWith('shared action '));
    const isOwn = match && !isCopy;
    return isOwn ? [{ title: match[1].trim(), parts }] : [];
  });
}

/** Commas in quotation marks do not divide a list. */
function partsOf(text) {
  const parts = [''];
  let isQuoted = false;
  for (const letter of text) {
    isQuoted = isQuoted !== (letter === '"');
    if (letter === ',' && !isQuoted) {
      parts.push('');
    } else {
      parts[parts.length - 1] += letter;
    }
  }
  return parts;
}

const same = (a, b) => a.toLowerCase() === b.toLowerCase();

/** Each name once, whatever its case is. */
function unique(items) {
  const seen = new Set();
  return items.filter((item) => {
    const key = item.label.toLowerCase();
    return !seen.has(key) && seen.add(key);
  });
}

/** `A; [B]; …` as a list. */
function parametersOf(name) {
  const help = HELP[name];
  return help ? help[0].split('; ').filter((p) => p !== '') : undefined;
}

function countText([least, most]) {
  const plural = (n) => `${n} argument${n === 1 ? '' : 's'}`;
  if (most === 0) {
    return 'no arguments';
  }
  if (most === 255) {
    return least === 0 ? 'arguments' : `at least ${plural(least)}`;
  }
  return least === most ? plural(most) : `${least} to ${plural(most)}`;
}

function titleOf(name) {
  const parameters = parametersOf(name);
  const limits = WORDS.functions[name];
  if (limits[1] === 0) {
    return `@${name}`;
  }
  return `@${name}(${parameters ? parameters.join('; ') : countText(limits)})`;
}

const functionNames = new Map(Object.keys(WORDS.functions).map((n) => [n.toUpperCase(), n]));

/**
 * The suggestions for a formula.
 * `lines` from the start of the formula, the last one up to the cursor;
 * `after` is the rest of the last line, and `all` the text of the formula.
 */
function inFormula({ lines, after, all, names, fields, place, invoked }) {
  const text = lines.join('\n');
  const state = scan(text);
  const typed = text.slice(state.from);
  if (typed.includes('\n') || state.inside === 'remark') {
    return [];
  }
  const range = { before: typed.length, after: 0 };
  const call = state.calls[state.calls.length - 1];
  const escaped = (name) => name.replace(/[\\"]/g, '\\$&');
  /** What a text can name that begins here. */
  const named = (before) => {
    const kind = nameKind(before, call, place);
    const known = kind === 'fields' ? [...fields, ...names.fields] : (kind && names[kind]) || [];
    const icon = kind === 'fields' ? 'field' : 'name';
    return unique(known.map((item) => ({ ...item, label: item.name, icon })));
  };
  if (state.inside === 'keyword') {
    if (/^\s*\d/.test(typed)) {
      return [];
    }
    const name = call ? call.name.toUpperCase() : '';
    const isCommand = ['COMMAND', 'POSTEDCOMMAND'].includes(name) && call.argument === 0;
    const known = functionNames.get(name);
    const words = isCommand ? WORDS.commands : KEYWORDS[known] || WORDS.keywords;
    const close = /^[\p{L}\d]*\]/u.exec(after);
    range.after = close ? close[0].length : 0;
    return words.map((label) => ({ label, insert: `${label}]`, kind: 'keyword', ...range }));
  }
  if (state.inside === 'text') {
    if (text[state.from - 1] !== '"') {
      return [];
    }
    const close = after.startsWith('"') ? '' : '"';
    return named(text.slice(0, state.from - 1)).map((item) => ({
      label: item.name,
      detail: item.kind,
      insert: escaped(item.name) + close,
      filter: escaped(item.name),
      kind: item.icon,
      ...range,
    }));
  }
  if (typed.startsWith('@')) {
    const hasArguments = /^\s*\(/.test(after);
    return Object.entries(WORDS.functions).map(([name, limits]) => {
      const opens = limits[1] > 0 && !hasArguments;
      return {
        label: `@${name}`,
        detail: titleOf(name),
        documentation: HELP[name] && HELP[name][1],
        insert: `@${name}${opens ? '(' : ''}`,
        // The cursor is between the parentheses; without arguments, behind them.
        closes: opens,
        kind: 'function',
        ...range,
      };
    });
  }
  if (/^[\d.]/.test(typed)) {
    return [];
  }
  // Where a name is expected, it comes with its quotation marks.
  const before = text.slice(0, state.from);
  const canBegin = /[;(:=>]\s*$/.test(before) && !after.startsWith('"');
  const quoted = (canBegin ? named(before) : []).map((item) => ({
    label: `"${item.name}"`,
    detail: item.kind,
    insert: `"${escaped(item.name)}"`,
    filter: item.name,
    kind: item.icon,
    first: true,
  }));
  if (typed === '' && !invoked) {
    return quoted.map((item) => ({ ...item, ...range }));
  }
  const variables = [...all.matchAll(/([\p{L}_$][\p{L}\d_$.]*)\s*:=/gu)].map((m) => m[1]);
  const statement = /(^|;)\s*$/.test(text.slice(0, state.from)) && state.calls.length === 0;
  return unique([
    ...quoted,
    ...(statement
      ? Object.entries(STATEMENTS).map(([label, detail]) => ({ label, detail, kind: 'keyword' }))
      : []),
    ...variables
      .filter((name) => !same(name, typed))
      .map((label) => ({ label, detail: 'in this formula', kind: 'variable' })),
    ...fields.map((f) => ({ label: f.name, detail: f.kind, kind: 'field' })),
    ...names.fields.map((f) => ({ label: f.name, detail: f.kind, kind: 'field', later: true })),
  ]).map((item) => ({ insert: item.label, ...item, ...range }));
}

/** What the text that begins here names: views, forms, fields and so on. */
function nameKind(before, call, place) {
  if (/(^|[^\p{L}\d_$@])Form\s*(=|!=|<>)\s*("[^"]*"\s*:\s*)*$/iu.test(before)) {
    return 'forms';
  }
  if (call) {
    const name = call.name.toUpperCase();
    if (['COMMAND', 'POSTEDCOMMAND'].includes(name)) {
      return call.argument > 0 && NAMED_BY_COMMAND[(call.keyword || '').toUpperCase()];
    }
    if (NAMED[name]) {
      return NAMED[name][call.argument];
    }
  }
  const [, kind] = /^computed (subform|image|view|outline) .*, value/.exec(place) || [];
  return kind && `${kind}s`;
}

/** Simple actions of an agent, or of an action, button or hotspot. */
function isSteps(section) {
  return section.name === 'simple actions' || section.name.endsWith(', click (simple actions)');
}

/** The same in the simple actions: below `run formula` and lines such as `to formula:`. */
function simpleFormulaAt(lines, line, section) {
  const heads = [
    [4, /^run formula/],
    [8, /^    \S+ formula:$/],
  ];
  for (const [depth, head] of heads) {
    const isInside = (n) => n >= section.first && n < section.end && lines[n].startsWith(' '.repeat(depth));
    let first = line;
    while (isInside(first)) {
      first -= 1;
    }
    if (first < line && first >= section.first && head.test(lines[first])) {
      let end = line;
      while (isInside(end)) {
        end += 1;
      }
      return { first: first + 1, end, place: lines[first] };
    }
  }
  return undefined;
}

/** The formula that a line of a design text belongs to. */
function formulaAt(lines, line, section) {
  if (/\(formula\)$/.test(section.name)) {
    return { first: section.first, end: section.end, place: section.name };
  }
  if (isSteps(section)) {
    return simpleFormulaAt(lines, line, section);
  }
  if (!['columns', 'view', 'replication'].includes(section.name) || !lines[line].startsWith('    ')) {
    return undefined;
  }
  const isInside = (n) => n >= section.first && n < section.end && lines[n].startsWith('    ');
  let first = line;
  while (isInside(first - 1)) {
    first -= 1;
  }
  let end = line + 1;
  while (isInside(end)) {
    end += 1;
  }
  const head = first > section.first ? lines[first - 1] : '';
  if (section.name === 'view') {
    return /^background image: *$/.test(head) ? { first, end, place: head } : undefined;
  }
  if (section.name === 'replication') {
    return /^formula: *$/.test(head) ? { first, end, place: 'selection:' } : undefined;
  }
  const isFormula = /^(selection:|column \d+:|  hidden when:|  twistie image: *$)/.test(head);
  return isFormula && !lines[first].startsWith('    constant:')
    ? { first, end, place: head }
    : undefined;
}

/** The formula at a place, for a text of the design or a file with one formula. */
function findFormula({ language, lines, line }) {
  if (language === 'nsf-formula') {
    return { first: 0, end: lines.length, place: '' };
  }
  const section = sectionsOf(lines).find((s) => line >= s.first && line < s.end);
  return section && formulaAt(lines, line, section);
}

const NO_NAMES = { fields: [] };

/** Sections whose lines have others below them, with spaces or a tab in front. */
const WITH_LINES_BELOW = ['fields', 'buttons', 'images', 'embedded elements', 'hotspots', 'sections', 'tables'];
const SPACES = '    ';

/**
 * The suggestions at a place. `kind` is the folder of the element, such as
 * `forms`, and `names` are those of the database. Each suggestion replaces
 * `before` characters in front of the cursor and `after` behind it.
 */
function suggest({ language, kind, lines, line, character, names = NO_NAMES, invoked = false }) {
  const before = lines[line].slice(0, character);
  const after = lines[line].slice(character);
  const isForm = language !== 'nsf-formula' && ['forms', 'subforms'].includes(kind);
  const isSharedField = language !== 'nsf-formula' && kind === 'shared-fields';
  const isView = language !== 'nsf-formula' && ['views', 'folders', 'shared-columns'].includes(kind);
  const hasStyles = isForm || (language !== 'nsf-formula' && ['pages', 'help'].includes(kind));
  const hasEvents = language !== 'nsf-formula' && Object.hasOwn(EVENT_FORMULAS, kind);
  const fields = language === 'nsf-formula' ? [] : fieldsOf(lines);
  const sections = language === 'nsf-formula' ? [] : sectionsOf(lines);
  const section = sections.find((s) => line >= s.first && line < s.end);
  const formula = findFormula({ language, lines, line });

  // The editor can begin lines with a tab, for example if a script in the file does.
  const isIndented = (l, i) => i >= section.first && i < section.end && l.startsWith('\t');
  if (section && WITH_LINES_BELOW.includes(section.name) && lines.some(isIndented)) {
    const spaced = lines.map((l, i) => (isIndented(l, i) ? l.replace('\t', SPACES) : l));
    const shift = before.startsWith('\t') ? SPACES.length - 1 : 0;
    const found = suggest({ language, kind, lines: spaced, line, character: character + shift, names, invoked });
    return found.map((s) => ({ ...s, before: Math.min(s.before, before.length) }));
  }

  const hasActions = language !== 'nsf-formula' && WITH_ACTIONS.includes(kind);

  const isHeading = (formula ? /^--/ : /^-/).test(before) && !HEADING.test(lines[line]);
  const hasLines = language !== 'nsf-formula' && Object.hasOwn(LINES, kind);
  if (hasLines && isHeading) {
    return lineHeadings({ lines, line, before, after, sections, kind });
  }
  if (language !== 'nsf-formula' && kind === 'database' && isHeading) {
    const isBehind = sections.some((s) => s.name === 'properties');
    return isBehind ? databaseHeadings({ lines, line, before, after, sections }) : [];
  }
  const isAgent = language !== 'nsf-formula' && kind === 'agents';
  if (isAgent && isHeading) {
    return agentHeadings({ lines, line, before, after, sections });
  }
  if ((hasStyles || hasActions || hasEvents || isSharedField) && isHeading) {
    return headings({ lines, line, before, after, sections, fields, isForm, hasStyles, kind });
  }
  if (section && kind === 'database' && section.name === 'replication' && /^formula: /.test(before)) {
    const [, own] = /^formula: (.*)$/.exec(before);
    const all = own + after;
    return inFormula({ lines: [own], after, all, names, fields, place: 'selection:', invoked });
  }
  if (formula) {
    return inFormula({
      lines: [...lines.slice(formula.first, line), before],
      after,
      all: lines.slice(formula.first, formula.end).join('\n'),
      names,
      fields,
      place: formula.place,
      invoked,
    });
  }
  if (!section) {
    return language === 'nsf-formula' || kind === 'database' ? [] : inHead({ lines, before, after, sections, invoked, kind });
  }
  if (isAgent) {
    return section.name === 'agent'
      ? inOptions({ lines, before, after, section, invoked, options: AGENT })
      : inSteps({ lines, line, before, after, section, invoked, names });
  }
  if (isSteps(section)) {
    return inSteps({ lines, line, before, after, section, invoked, names });
  }
  if (kind === 'database') {
    if (section.name === 'properties') {
      return inProperties({ lines, before, after, section, invoked, names });
    }
    return Object.hasOwn(OF_DATABASE, section.name)
      ? inDatabase({ lines, before, after, section, invoked, names })
      : [];
  }
  if (hasLines && section.name === LINES[kind].section) {
    return inLines({ lines, line, before, after, section, names, invoked, kind });
  }
  if ((hasStyles || isView) && section.name === 'styles') {
    return inStyles({ lines, before, after, section, invoked, isView });
  }
  if (hasStyles && section.name === 'text' && /\{[^{}[\]]*$/.test(before)) {
    return inBraces({ before, after, styles: stylesOf(lines) });
  }
  if (hasStyles && section.name === 'text' && /^\|{0,2}$/.test(before) && after === '') {
    return inCells({ lines, line, before, section, invoked });
  }
  if (hasStyles && section.name === 'text') {
    const canHaveHeader = kind === 'forms';
    return inText({ lines, line, before, after, sections, section, fields, names, isForm, canHaveHeader });
  }
  if (hasStyles && section.name === 'buttons') {
    return inButtons({ lines, line, before, after, sections, section, fields, invoked });
  }
  if (hasStyles && section.name === 'images') {
    return inImages({ lines, line, before, after, sections, section, invoked });
  }
  if (hasStyles && section.name === 'embedded elements') {
    return inEmbedded({ lines, line, before, after, section, invoked, names });
  }
  if (hasStyles && section.name === 'sections') {
    return inSections({ lines, line, before, after, section, invoked });
  }
  if (hasStyles && section.name === 'hotspots') {
    return inHotspots({ lines, line, before, after, section, invoked, names });
  }
  if (hasStyles && section.name === 'tables') {
    return inTables({ lines, line, before, after, sections, section, invoked });
  }
  if ((isForm || isSharedField) && section.name === 'fields') {
    return inFields({ lines, line, before, after, sections, fields, invoked, names, isForm });
  }
  if (section.name === 'view' && isView) {
    // Options begin in front; only formulas have spaces.
    if (before.startsWith(' ')) {
      return [];
    }
    const options = { ...VIEW, 'background image': withImages(VIEW['background image'], names) };
    if (sections.some((s) => s.name === 'calendar')) {
      delete options.headings;
    }
    return withFormulaBelow(inOptions({ lines, before, after, section, invoked, options }));
  }
  if (hasStyles && [`${section.name}s`, section.name].includes(kind)) {
    const options = formOptions(lines, kind, names);
    return inOptions({ lines, before, after, section, invoked, options });
  }
  if (section.name === 'calendar' && isView) {
    return inCalendar({ lines, before, after, section, invoked });
  }
  if (section.name === 'actions' && hasActions) {
    return inActions({ lines, line, before, after, section, invoked, kind });
  }
  if (section.name === 'columns' && isView) {
    // A shared column cannot come from another one.
    const shared = kind === 'shared-columns' ? [] : names.sharedColumns || [];
    return inColumns({ lines, line, before, after, section, invoked, shared, names });
  }
  return [];
}

const COMPUTED = {
  text: 'the text that is shown',
  subform: 'the name of the subform',
  image: 'the name of the image',
  view: 'the name of the view',
  outline: 'the name of the outline',
};

/** The computed texts, subforms, images and so on in the text of a form or page: where their formulas belong. */
function piecesOf(lines) {
  const section = sectionsOf(lines).find((s) => s.name === 'text');
  const text = section ? lines.slice(section.first, section.end).join('\n') : '';
  return [...text.matchAll(/\[computed(?: (subform|image|view|outline))?: ([^\][]+)\]/g)].map(
    ([, kind = 'text', name]) => [`computed ${kind} ${name}`, COMPUTED[kind]],
  );
}

function agentHeadings({ lines, line, before, after, sections }) {
  const gap = line > 0 && lines[line - 1] !== '' ? '\n' : '';
  const isFree = ([name]) => !sections.some((s) => s.name === name);
  return Object.entries(AGENT_SECTIONS)
    .filter(isFree)
    .map(([name, detail]) => ({
      label: name,
      detail,
      insert: `${gap}---- ${name} ----\n`,
      filter: `---- ${name} ----`,
      kind: 'heading',
      before: before.length,
      after: after.length,
    }));
}

/** Names that can be between the quotes of a condition or simple action. */
const NAMES_AFTER = [
  [/^(?:set|append to) field "([^"]*)$/, 'fields'],
  [/^field "([^"]*)$/, 'fields'],
  [/^    "([^"]*)$/, 'fields'],
  [/^(?:modify fields by|like) form "([^"]*)$/, 'forms'],
  [/^form (?:"[^"]*", ?)*"([^"]*)$/, 'forms'],
  [/^(?:folder|(?:move to|copy to|remove from) folder|    view:) "([^"]*)$/, 'views'],
  [/^run agent "([^"]*)$/, 'agents'],
];

/** The conditions of an agent or simple actions, one in a line, and the lines below one. */
function inSteps({ lines, line, before, after, section, invoked, names }) {
  for (const [place, kind] of NAMES_AFTER) {
    const typed = place.exec(before);
    if (typed) {
      const rest = /^[^"]*/.exec(after)[0];
      return unique(
        (names[kind] || []).map(({ name, kind: detail }) => ({
          label: name,
          detail,
          insert: name.replace(/"/g, '""'),
          kind: 'name',
          before: typed[1].length,
          after: rest.length,
        })),
      );
    }
  }
  if (before === '' && !invoked) {
    return [];
  }
  const range = { kind: 'heading', before: before.length, after: after.length };
  if (!before.startsWith(' ')) {
    const isSearch = section.name === 'search';
    const all = isSearch ? Object.entries(CONDITIONS).map(([k, v]) => [k, [v]]) : Object.entries(SIMPLE);
    return all.map(([label, [detail]]) => ({ label, detail, insert: label, ...range }));
  }
  if (!/^    [^:]*$/.test(before) || before.startsWith('     ')) {
    return [];
  }
  // The action that these lines belong to.
  let first = line;
  while (first > section.first && (lines[first] === '' || lines[first].startsWith(' '))) {
    first -= 1;
  }
  const [, below] = (Object.hasOwn(SIMPLE, lines[first]) && SIMPLE[lines[first]]) || [];
  let end = line;
  while (end < section.end && (lines[end] === '' || lines[end].startsWith(' '))) {
    end += 1;
  }
  const others = lines.slice(first + 1, end).filter((_, i) => first + 1 + i !== line);
  const own = others.map((l) => (/^    (\S[^:]*):/.exec(l) || [])[1]);
  return Object.entries(BELOW[below] || {})
    .filter(([name]) => !own.includes(name) && !own.includes(name.replace(/ formula$/, '')))
    .filter(([name]) => !own.includes(`${name} formula`))
    .map(([label, [detail, value]]) => ({
      label,
      detail,
      insert: value === undefined ? `    ${label}:\n        ` : `    ${label}: ${value}`,
      filter: `    ${label}`,
      ...range,
    }));
}

/** Formulas that a field can get, and the list of fields. */
function headings({ lines, line, before, after, sections, fields, isForm, hasStyles, kind }) {
  const range = { before: before.length, after: after.length };
  const gap = line > 0 && lines[line - 1] !== '' ? '\n' : '';
  const names = new Set(sections.map((s) => s.name.toLowerCase()));
  const item = (heading, detail) => ({
    label: heading,
    detail,
    insert: `${gap}---- ${heading} ----\n`,
    filter: `---- ${heading} ----`,
    kind: 'heading',
    ...range,
  });
  // Behind a formula or script, a list would be a part of it.
  const isLate = sections.some((s) => s.first <= line && / \((formula|LotusScript|JavaScript|simple actions)\)$/.test(s.name));
  const items = [];
  for (const [name, detail] of isLate ? [] : Object.entries(FIRST_SECTIONS[kind] || {})) {
    if (!names.has(name)) {
      items.push(item(name, detail));
    }
  }
  const places = [];
  const hasFields = isForm || kind === 'shared-fields';
  if (hasFields && !names.has('fields') && !isLate) {
    items.push(item('fields', 'the types of the fields'));
  }
  if (hasStyles && !names.has('buttons') && !isLate) {
    items.push(item('buttons', 'the buttons in the text'));
  }
  if (hasStyles && !names.has('images') && !isLate && imagesIn(lines).length > 0) {
    items.push(item('images', 'sizes and captions of the images in the text'));
  }
  if (hasStyles && !names.has('embedded elements') && !isLate && embeddedIn(lines).length > 0) {
    items.push(item('embedded elements', 'sizes and more of the views and other elements in the text'));
  }
  const hotspots = hasStyles ? hotspotsIn(lines) : [];
  if (!names.has('hotspots') && !isLate && hotspots.length > 0) {
    items.push(item('hotspots', 'the links, pop-ups and actions in the text'));
  }
  for (const { name, kind: what } of hotspots) {
    const place = `hotspot ${name}`;
    const has = (rest) => names.has(`${place}${rest}`.toLowerCase());
    const hasCode = [...names].some((n) => n.startsWith(`${place.toLowerCase()} (`) || n.startsWith(`${place.toLowerCase()}, `));
    if (/^action\b/.test(what) && !hasCode) {
      items.push(item(`${place}, click (formula)`, ACTION_FORMULAS.click));
      items.push(item(`${place}, click (simple actions)`, CLICK_ACTIONS));
      items.push(item(`${place} (LotusScript)`, 'a script for the click'));
      places.push(place);
    }
    if (/ from a formula\b/.test(what) && !has(', value (formula)')) {
      items.push(item(`${place}, value (formula)`, what.startsWith('link') ? 'where the link leads' : 'the text of the pop-up'));
    }
    if (/^link to element from a formula\b/.test(what) && !has(', kind of the element (formula)')) {
      items.push(item(`${place}, kind of the element (formula)`, 'such as "page"'));
    }
  }
  const parts = hasStyles ? partsIn(lines) : [];
  if (!names.has('sections') && !isLate && parts.length > 0) {
    items.push(item('sections', 'the titles and the look of the sections in the text'));
  }
  for (const { name, kind: what } of parts) {
    const heading = `section ${name}, title (formula)`;
    if (/, title from a formula\b/.test(what) && !names.has(heading)) {
      items.push(item(heading, 'the title of the section'));
    }
  }
  const ofImage = 'background, name of a resource (formula)';
  if (hasStyles && lines.includes('background image: by a formula') && !names.has(ofImage)) {
    items.push(item(ofImage, 'the name of the image in the background'));
  }
  for (const { name } of hasStyles ? buttonsOf(lines) : []) {
    const place = `button ${name}`;
    if (![...names].some((n) => n.startsWith(`${place.toLowerCase()} (`) || n.startsWith(`${place.toLowerCase()}, `))) {
      items.push(item(`${place}, click (formula)`, ACTION_FORMULAS.click));
      items.push(item(`${place}, click (simple actions)`, CLICK_ACTIONS));
      items.push(item(`${place} (LotusScript)`, 'a script for the click'));
      places.push(place);
    }
  }
  for (const [place, detail] of hasStyles ? piecesOf(lines) : []) {
    const heading = `${place}, value (formula)`;
    if (!names.has(heading.toLowerCase())) {
      items.push(item(heading, detail));
    }
  }
  for (const { kind: what, name } of hasStyles ? embeddedIn(lines) : []) {
    const heading = `${what} ${name}, single category (formula)`;
    if (what.endsWith('view') && !names.has(heading.toLowerCase())) {
      items.push(item(heading, 'it only shows this category'));
    }
  }
  for (const styles of hasStyles ? stylesWithoutFormula(lines, sections) : []) {
    items.push(item(`paragraph ${styles}, hide when (formula)`, 'the paragraphs are hidden if this is true'));
  }
  if (!names.has('actions') && WITH_ACTIONS.includes(kind)) {
    items.push(item('actions', 'the bar with the actions'));
  }
  if (kind === 'views' && !names.has('calendar')) {
    items.push(item('calendar', 'the view shows its documents in a calendar'));
  }
  for (const option of WITH_ACTIONS.includes(kind) ? ['bar image', 'button image'] : []) {
    const heading = `actions, ${option} (formula)`;
    const isComputed = lines.some((l) => l.startsWith(`${option}: by a formula`));
    if (isComputed && !names.has(heading)) {
      items.push(item(heading, 'the name of the image'));
    }
  }
  for (const { title, parts } of actionsOf(lines, kind)) {
    if (parts.includes('image by a formula')) {
      const heading = `action ${title}, name of a resource (formula)`;
      if (!names.has(heading.toLowerCase())) {
        items.push(item(heading, 'the name of the image'));
      }
    }
    const hasCommand = parts.some((part) => Object.hasOwn(COMMANDS, part));
    const has = (event) => names.has(`action ${title}, ${event} (formula)`.toLowerCase());
    const start = `action ${title}, on`.toLowerCase();
    const hasEvents = [...names].some((n) => n.startsWith(start) && n.endsWith(' (javascript)'));
    const hasScript = hasEvents || names.has(`action ${title} (lotusscript)`.toLowerCase());
    const hasSteps = names.has(`action ${title}, click (simple actions)`.toLowerCase());
    const hasClick = hasCommand || has('click') || hasScript || hasSteps;
    for (const [event, detail] of Object.entries(ACTION_FORMULAS)) {
      const isPossible = { click: !hasClick, 'parent label': title.includes('\\') }[event];
      if (isPossible !== false && !has(event)) {
        items.push(item(`action ${title}, ${event} (formula)`, detail));
      }
    }
    if (!hasClick) {
      items.push(item(`action ${title}, click (simple actions)`, CLICK_ACTIONS));
      items.push(item(`action ${title} (LotusScript)`, 'a script for the click'));
      places.push(`action ${title}`);
    }
  }
  for (const { name, kind } of hasFields ? fields : []) {
    const [type, editing] = kind.split(', ');
    const possible = TYPES.includes(type) && !kind.endsWith(', shared');
    const all = editing === 'editable' && type !== 'rich text';
    const canHave = (event) =>
      event === 'default value' || (event === 'choices' ? type === 'choices' : all);
    for (const [event, detail] of possible ? Object.entries(FORMULAS) : []) {
      const heading = `field ${name}, ${event} (formula)`;
      if (canHave(event) && !names.has(heading.toLowerCase())) {
        items.push(item(heading, detail));
      }
    }
  }
  const own = { names: sections.map((s) => s.name), fields: hasFields ? fields.map((f) => f.name) : [] };
  const later = Object.entries(EVENT_FORMULAS[kind] || {}).map(([name, detail]) => [`${name} (formula)`, detail]);
  if (later.length > 0) {
    later.push(['LotusScript', 'procedures for the events, such as Queryopen']);
  }
  if (later.length > 0 && kind !== 'database-script') {
    later.push(['globals (LotusScript)', 'what all scripts of the element can use']);
  }
  for (const { name, kind: type } of hasFields ? fields : []) {
    if (!type.endsWith('shared')) {
      later.push([`field ${name} (LotusScript)`, 'Entering, Exiting and other events']);
    }
  }
  for (const [heading, detail] of [...later.filter(([h]) => !names.has(h.toLowerCase())), ...eventHeadings({ kind, places, ...own })]) {
    items.push({ ...item(heading, detail), later: true });
  }
  return items;
}

/** In the first lines: names, language, access and protection. */
function inHead({ lines, before, after, sections, invoked, kind }) {
  const own = lines.slice(0, sections.length > 0 ? sections[0].first - 1 : lines.length);
  const value = /^(language|protected from refresh|passes protection on): ?(.*)$/.exec(before);
  if (value) {
    const values = value[1] === 'language' ? Object.entries(LANGUAGES) : Object.keys(YES_NO).map((label) => [label, '']);
    return values.map(([label, detail]) => ({
      label,
      detail,
      insert: label,
      kind: 'type',
      before: value[2].length,
      after: after.length,
    }));
  }
  if (before.includes(':') || after !== '' || (before === '' && !invoked)) {
    return [];
  }
  const isFree = (name) => HEAD_LISTS.includes(name) || !own.some((l) => l.startsWith(`${name}:`));
  return Object.entries(HEAD)
    .filter(([name, [, isPossible]]) => isPossible(kind) && isFree(name))
    .map(([label, [detail]]) => ({
      label,
      detail,
      insert: `${label}: `,
      again: ['language', 'protected from refresh'].includes(label),
      kind: 'heading',
      before: before.length,
      after: 0,
    }));
}

/** After a `{` in the text of a form: the names of styles. */
function inBraces({ before, after, styles }) {
  const [, start, braces, typed] = /^(.*?)(\{+)([^{}]*)$/.exec(before);
  // Two are for a brace that is part of the text.
  if (braces.length % 2 === 0) {
    return [];
  }
  const rest = /^[\p{L}\d_-]*\}/u.exec(after);
  const range = { before: typed.length, after: rest ? rest[0].length : 0 };
  const isMark = /^\|\|?$/.test(start);
  const isBegin = /^(\|\|?(\{[^{}]*\})? )?$/.test(start);
  const fits = { font: !isMark, paragraph: isBegin, cell: isMark };
  const possible = styles.filter(
    ({ kind, name }) => fits[kind] && (kind === 'font' || name !== 'default'),
  );
  return possible.map(({ kind, name, look }) => ({
    label: name,
    detail: `${kind}: ${look}`,
    insert: `${name}}`,
    kind: 'type',
    first: kind === 'paragraph',
    ...range,
  }));
}

/** In the list of styles: new ones, and their properties. */
function inStyles({ lines, before, after, section, invoked, isView }) {
  const head = /^(font|paragraph|cell) [^\s:]+: ?/.exec(before);
  if (!head) {
    if (!/^\w*$/.test(before) || after !== '' || (before === '' && !invoked)) {
      return [];
    }
    const range = { insert: '', kind: 'heading', before: before.length, after: 0 };
    const missing = (kind) => {
      const own = lines.slice(section.first, section.end);
      return !own.some((line) => line.startsWith(`${kind} default:`));
    };
    const name = (kind) => (missing(kind) ? 'default' : 'name');
    const items = [
      {
        label: 'font',
        detail: `a new style for ${isView ? 'columns' : 'texts and fields'}`,
        snippet: `font \${1:${name('font')}}: \${2:Arial} \${3:10}`,
        ...range,
      },
      {
        label: 'paragraph',
        detail: 'a new style for lines',
        snippet: `paragraph \${1:${name('paragraph')}}: $0`,
        ...range,
      },
      {
        label: 'cell',
        detail: 'a new look for cells of tables',
        snippet: `cell \${1:${name('cell')}}: $0`,
        ...range,
      },
    ];
    // Views only have fonts.
    return isView ? items.slice(0, 1) : items;
  }
  if (head[1] === 'cell') {
    return inList({ groups: CELL, value: before.slice(head[0].length), after });
  }
  const parts = before.slice(head[0].length).split(',');
  const typed = parts.pop().replace(/^ /, '');
  const rest = /^[^,]*/.exec(after)[0];
  const range = { before: typed.length, after: rest.length };
  const isFont = head[1] === 'font';
  if (isFont && parts.length === 0) {
    // The size stays.
    const size = / \d+$/.exec(typed + rest);
    return Object.entries(TYPEFACES).map(([label, detail]) => ({
      label,
      detail,
      insert: `${label}${size ? size[0] : ' 10'}`,
      kind: 'type',
      ...range,
    }));
  }
  const used = [...parts, ...after.slice(rest.length).split(',')].map((p) => p.trim());
  const isUsed = (name) =>
    used.some((p) => (name.endsWith(' ') ? new RegExp(`^${name}\\d`).test(p) : p === name));
  const isColor = (group) => '#' in group && used.some((p) => p.startsWith('#'));
  return (isFont ? FONT : PARAGRAPH)
    .filter((group) => !isColor(group) && !Object.keys(group).some(isUsed))
    .flatMap((group) => Object.entries(group))
    .filter(([name]) => !isView || name !== 'system color')
    .map(([label, detail]) => ({
      label: label.trim(),
      detail,
      insert: label,
      kind: 'type',
      ...range,
    }));
}

/** An option whose values are also the images of the database. */
function withImages([detail, others, usual], names) {
  const images = (names.images || []).map(({ name }) => [`"${name}"`, '']);
  return [detail, { ...others, ...Object.fromEntries(images) }, usual];
}

/** The formula begins in the next line, without a space behind the colon. */
function withFormulaBelow(found) {
  return found.map((item) => {
    const isBelow = item.label === FROM_FORMULA;
    return isBelow ? { ...item, insert: '\n    ', before: item.before + 1 } : item;
  });
}

/** The options that this kind of element has. */
function formOptions(lines, kind, names) {
  const own = Object.entries(FORM_LINES).filter(([, option]) => option[3].split(' ').includes(kind));
  const options = Object.fromEntries(own);
  if (options['background image']) {
    options['background image'] = withImages(options['background image'], names);
  }
  if (kind === 'forms') {
    const fields = fieldsOf(lines).filter((field) => field.kind.startsWith('rich text'));
    const ways = { link: 'a link to it', 'rich text': 'its contents', collapsed: 'its contents, collapsed' };
    const values = fields.flatMap(({ name }) =>
      Object.entries(ways).map(([way, detail]) => [`${way} in ${name}`, detail]),
    );
    const [detail, none, usual] = options['inherit document'];
    options['inherit document'] = [detail, { ...none, ...Object.fromEntries(values) }, usual];
  }
  return options;
}

/** In the options of a view or a bar: those that are missing, and their values. */
function inOptions({ lines, before, after, section, invoked, options }) {
  const colon = before.indexOf(':');
  if (colon < 0) {
    if (before === '' && !invoked) {
      return [];
    }
    const rest = /^[^:]*(: ?)?/.exec(after)[0];
    const own = lines.slice(section.first, section.end).map((l) => l.split(':')[0].trim());
    const present = (before + rest).split(':')[0].trim();
    const isFree = (name) => name === present || !own.includes(name);
    // The values come next, if there is none yet. Fonts have the names of the styles.
    const hasValues = (label, values) => / font$/.test(label) || Object.keys(values || {}).length > 0;
    const isOpen = after.length === rest.length;
    return Object.entries(options)
      .filter(([name]) => isFree(name))
      .map(([label, [detail, values, usual]]) => ({
        label,
        detail: `${detail}${detail ? '; ' : ''}usually ${usual}`,
        insert: `${label}: `,
        again: isOpen && hasValues(label, values),
        kind: 'heading',
        before: before.length,
        after: rest.length,
      }));
  }
  const name = before.slice(0, colon).trim();
  const option = Object.hasOwn(options, name) ? options[name] : undefined;
  const parts = before.slice(colon + 1).split(',');
  const typed = parts.pop().replace(/^ /, '');
  const second = Object.hasOwn(SECOND, name) && SECOND[name];
  const isList = name === 'hidden in';
  const hasSecond = parts.length === 1 || (isList && parts.length > 1);
  const values = parts.length === 0 ? option && option[1] : hasSecond && second;
  const rest = /^[^,]*/.exec(after)[0];
  const isKept = after.length > rest.length;
  const used = isList ? [...parts, ...after.slice(rest.length).split(',')].map((p) => p.trim()) : [];
  const free = Object.entries(values || {}).filter(([label]) => !used.includes(label));
  return free.map(([label, detail]) => ({
    label: label.replace(/, $/, ''),
    detail,
    insert: isKept ? label.replace(/, $/, '') : label,
    kind: 'type',
    before: typed.length,
    after: rest.length,
  }));
}

/** What the database opens, by the word in front of the name. */
const OPENED = { frameset: 'framesets', page: 'pages', XPage: 'xpages', 'first document in view': 'views' };

/** The properties of the database, and the names of the elements that it opens. */
function inProperties({ lines, before, after, section, invoked, names }) {
  const opened = /^open in (?:Notes|browsers): ([^"]+) "([^"]*)$/.exec(before);
  if (opened) {
    const rest = /^[^"]*/.exec(after)[0];
    const end = after.length > rest.length ? '' : '"';
    return unique(
      (names[OPENED[opened[1]]] || []).map(({ name, kind }) => ({
        label: name,
        detail: kind,
        insert: `${name.replace(/"/g, '""')}${end}`,
        kind: 'name',
        before: opened[2].length,
        after: rest.length,
      })),
    );
  }
  const found = inOptions({ lines, before, after, section, invoked, options: PROPERTIES });
  // A name follows.
  return found.map((item) => {
    const isOpen = item.insert.endsWith('"');
    return isOpen ? { ...item, label: item.label.slice(0, -2), again: true } : item;
  });
}

/** Sections behind the properties of the database. Archiving is there once. */
function databaseHeadings({ lines, line, before, after, sections }) {
  const gap = line > 0 && lines[line - 1] !== '' ? '\n' : '';
  const isFree = ([name]) => name !== 'archiving' || !sections.some((s) => s.name === name);
  return Object.entries(DATABASE_HEADINGS)
    .filter(isFree)
    .map(([name, [detail, first]]) => ({
      label: name,
      detail,
      insert: `${gap}---- ${name} ----\n${first}`,
      filter: `---- ${name} ----`,
      kind: 'heading',
      before: before.length,
      after: after.length,
    }));
}

/** The lines of these sections. Some have lists with commas between the entries. */
function inDatabase({ lines, before, after, section, invoked, names }) {
  const options = OF_DATABASE[section.name];
  const list = /^(views|elements|fields|schedule): ?(.*)$/.exec(before);
  if (!list || !Object.hasOwn(options, list[1])) {
    return inOptions({ lines, before, after, section, invoked, options });
  }
  const [, name, value] = list;
  const days = name === 'schedule' ? /^\S* on (.*)$/.exec(value) : undefined;
  if (name === 'schedule' && !days) {
    return inOptions({ lines, before, after, section, invoked, options });
  }
  const isQuoted = name === 'views';
  // A comma can be part of a name between quotes.
  const parts = (days ? days[1] : value).match(isQuoted ? /(?:"[^"]*"?|[^",])+|(?<=,)$|^$/g : /[^,]+|(?<=,)$|^$/g);
  const typed = parts.pop().trimStart();
  const rest = (isQuoted && typed.startsWith('"') ? /^[^"]*"?/ : /^[^,]*/).exec(after)[0];
  const used = [...parts, ...after.slice(rest.length).split(',')].map((part) => part.trim());
  const known = {
    views: () => (names.views || []).map((v) => [`"${v.name.replace(/"/g, '""')}"`, v.kind, v.name]),
    fields: () => (names.fields || []).map((f) => [f.name, f.kind]),
    elements: () => Object.entries(options.elements[1]).filter(([e]) => e !== 'none' || parts.length === 0),
    schedule: () => WEEK.map((day) => [day, '']),
  };
  const free = known[name]().filter(([text]) => !used.includes(text));
  return unique(
    free.map(([text, detail, label = text]) => ({
      label,
      detail,
      insert: text,
      filter: text,
      kind: isQuoted || name === 'fields' ? 'name' : 'type',
      before: typed.length,
      after: rest.length,
    })),
  );
}

/** The properties of a calendar; it can have several formats, and names of fonts. */
function inCalendar({ lines, before, after, section, invoked }) {
  const list = /^(formats|.* font):(.*)$/.exec(before);
  if (!list) {
    return inOptions({ lines, before, after, section, invoked, options: CALENDAR });
  }
  const parts = list[2].split(',');
  const typed = parts.pop().replace(/^ /, '');
  const rest = /^[^,]*/.exec(after)[0];
  const used = [...parts, ...after.slice(rest.length).split(',')].map((part) => part.trim());
  const fonts = stylesOf(lines).filter((style) => style.kind === 'font');
  const values =
    list[1] === 'formats' ? FORMATS : Object.fromEntries(fonts.map(({ name, look }) => [name, look]));
  return Object.entries(values)
    .filter(([label]) => !used.includes(label))
    .map(([label, detail]) => ({
      label,
      detail,
      insert: label,
      kind: 'type',
      before: typed.length,
      after: rest.length,
    }));
}

/** The bar, new actions, and the properties of an action. */
function inActions({ lines, line, before, after, section, invoked, kind }) {
  const inside = /^action \d+: ".*?" ?\((.*)$/.exec(before);
  if (inside) {
    const parts = partsOf(inside[1]);
    const typed = parts.pop().replace(/^ /, '');
    const others = partsOf(after.replace(/\)$/, ''));
    const rest = others.shift();
    const used = [...parts, ...others].map((part) => part.trim());
    const isCopy = kind !== 'shared-actions' && used.some((part) => part.startsWith('shared action '));
    if (typed.includes('"') || isCopy) {
      return [];
    }
    const start = (name) => name.replace(/".*"$/, '"');
    const isUsed = (name) =>
      used.some((part) => part === name || (/[ "]$/.test(start(name)) && part.startsWith(start(name))));
    return ACTION.filter((group) => !Object.keys(group).some(isUsed))
      .flatMap((group) => Object.entries(group))
      .map(([label, detail]) => ({
        label: label.trim(),
        detail,
        insert: label,
        kind: 'type',
        before: typed.length,
        after: rest.length,
      }));
  }
  if (/^action\b/.test(before) && /\d|:/.test(before)) {
    return [];
  }
  const font = /^button font: ?(.*)$/.exec(before);
  if (font) {
    const own = [`font bar: ${font[1]}`];
    return inStyles({ lines: own, before: own[0], after, section: { first: 0, end: 1 } });
  }
  const items = inOptions({ lines, before, after, section, invoked, options: BAR });
  const canBegin = /^\w*$/.test(before) && after === '' && (before !== '' || invoked);
  if (!canBegin) {
    return items;
  }
  const isAction = (l) => /^action \d+:/.test(l);
  const count = lines.slice(section.first, line).filter(isAction).length + 1;
  const range = { insert: '', kind: 'heading', before: before.length, after: 0 };
  return [
    {
      label: 'action',
      detail: 'a new action; it needs a section with its formula or script',
      snippet: `action ${count}: "\${1:Title}"$0`,
      ...range,
    },
    {
      label: 'action with a command',
      detail: 'a new action with a command of Notes',
      snippet: `action ${count}: "\${1:Edit}" (\${2:edit})$0`,
      ...range,
    },
    ...items,
  ];
}

/** The usual names of frames in Notes. */
const USUAL_FRAMES = ['NotesView', 'NotesPreview', '_self', '_top', '_blank'];
const CONTENTS = {
  ...Object.fromEntries(Object.entries(OPENS).map(([name, [detail]]) => [`${name} "`, detail])),
  'view from a formula': 'it needs a section name of the element (formula)',
  'page from a formula': 'it needs a section name of the element (formula)',
  'element from a formula': 'another one calculates the kind',
};
/** Designer only keeps a text above or below a neighbor, see `sidesOf`. */
const CAPTION = Object.fromEntries(
  ['caption', 'arrows', 'caption and arrows'].flatMap((shown) =>
    ['top', 'bottom', 'left', 'right'].map((side) => [`${shown} at the ${side}`, '']),
  ),
);
/** The properties in the lines of framesets and outlines; only one of a group is possible. */
const LINES = {
  framesets: {
    section: 'frames',
    frame: [
      CONTENTS,
      { 'links open in ': 'the frame for what is opened in this one' },
      { 'gets the focus': 'when the frameset opens' },
      { 'no action bar': 'of the view or form' },
      { 'no header': 'without the titles of the columns' },
      { 'simple appearance': '' },
      { 'scroll bars': 'always', 'no scroll bars': 'never' },
      { 'fixed size': 'nobody can move its border' },
      { '3D border': '' },
      { 'margin width ': 'such as 5px' },
      { 'margin height ': 'such as 5px' },
      CAPTION,
      { 'opens to ': 'the size when the arrows open it, such as 30%' },
      { 'caption font (': 'such as Arial 9, bold, white' },
      { 'caption background ': 'a color such as #1f4e79' },
    ],
    set: [
      { 'spacing ': 'between the frames, such as 5px' },
      { 'border ': 'the width of the borders, such as 3px' },
      { 'border color ': 'such as #1f4e79' },
    ],
    begin: [
      ['frame', 'an area with contents', 'frame ${1:Name}, page "${2:Page}"$0'],
      ['columns', 'areas side by side', 'columns ${1:200px *}\n    frame ${2:Left}\n    frame ${3:Right}$0'],
      ['rows', 'areas below each other', 'rows ${1:30% *}\n    frame ${2:Top}\n    frame ${3:Bottom}$0'],
    ],
  },
  outlines: {
    section: 'entries',
    entry: [
      {
        ...CONTENTS,
        action: 'it needs a section click (formula)',
        'no contents': 'a heading for the entries below it',
        'all other views': 'those without an entry of their own',
        'all other folders': 'those without an entry of their own',
        'all other private views': '',
        'all other private folders': '',
      },
      { 'opens in ': 'the frame for it' },
      { 'alias "': 'the name in formulas' },
      { 'popup "': 'a hint at the mouse' },
      { 'image "': 'in front of the text', 'image from a formula': '', 'without image': '' },
      { 'keeps the focus': 'the frame of the outline keeps it' },
      { 'hidden in Notes': '' },
      { 'hidden on the web': '' },
      { 'right to left': '' },
    ],
    begin: [['entry', 'one more entry', 'entry "${1:Label}", ${2:no contents}$0']],
  },
};

/** The parts of a line; commas in quotation marks and parentheses do not divide it. */
function lineParts(text) {
  const parts = [''];
  let depth = 0;
  let isQuoted = false;
  for (const letter of text) {
    isQuoted = isQuoted !== (letter === '"');
    if (!isQuoted) {
      depth = Math.max(0, depth + (letter === '(') - (letter === ')'));
    }
    if (letter === ',' && !isQuoted && depth === 0) {
      parts.push('');
    } else {
      parts[parts.length - 1] += letter;
    }
  }
  return parts;
}

const unquoted = (text) => text.replace(/^"(.*)"$/, '$1').replace(/""/g, '"');
const asFrame = (name) => (/[,"()]/.test(name) ? `"${name.replace(/"/g, '""')}"` : name);

/** The frames or entries of the text: their names in headings, and what their lines have. */
function linesOf(lines, kind) {
  const section = sectionsOf(lines).find((s) => s.name === LINES[kind].section);
  const found = section ? lines.slice(section.first, section.end) : [];
  return found.flatMap((line) => {
    const [first, ...parts] = lineParts(line.trim()).map((part) => part.trim());
    const match = /^(frame|entry)(?: (\d+)(?= |$))?(?: ?(.+))?$/.exec(first);
    if (!match || (kind === 'framesets') !== (match[1] === 'frame')) {
      return [];
    }
    const isFrame = match[1] === 'frame';
    const name = unquoted(isFrame ? first.slice('frame'.length).trim() : match[3] || '');
    const number = isFrame || !match[2] ? '' : ` ${match[2]}`;
    return [{ name, parts, place: `${match[1]}${number} ${name}`.trim() }];
  });
}

/** The sides of a frame with a border to another one in the same rows or columns. */
function sidesOf(lines, line) {
  const depth = (text) => /^ */.exec(text)[0].length;
  const own = depth(lines[line]);
  let index = 0;
  for (let i = line - 1; i >= 0 && !lines[i].startsWith('----'); i -= 1) {
    if (depth(lines[i]) === own) {
      index += 1;
    } else if (depth(lines[i]) < own) {
      const [kind, ...sizes] = lineParts(lines[i].trim())[0].split(/\s+/);
      const [first, last] = kind === 'rows' ? ['top', 'bottom'] : ['left', 'right'];
      return [...(index > 0 ? [first] : []), ...(index + 1 < sizes.length ? [last] : [])];
    }
  }
  return [];
}

/** Formulas that the frames or entries can get. */
function lineHeadings({ lines, line, before, after, sections, kind }) {
  const gap = line > 0 && lines[line - 1] !== '' ? '\n' : '';
  const names = new Set(sections.map((s) => s.name.toLowerCase()));
  const all = linesOf(lines, kind).flatMap(({ place, name, parts }) => {
    const has = (part) => parts.some((p) => p.startsWith(part) || p.endsWith(part));
    const isComputed = parts.some((p) => !p.startsWith('image ') && p.endsWith('from a formula'));
    const events =
      kind === 'framesets'
        ? { caption: parts.some((p) => /^caption (and|at|centered)/.test(p)) && 'the text of the caption' }
        : {
            label: name === '' && 'the text of the entry',
            click: has('action') && 'what a click does',
            image: has('image from a formula') && 'the name of the image',
            'target frame': !has('opens in ') && 'the frame that it opens in',
            'hide when': 'the condition for hiding it',
          };
    events['name of the element'] = isComputed && 'what is opened or shown';
    events['kind of the element'] = has('element from a formula') && 'such as "View" or "Page"';
    return Object.entries(events).flatMap(([event, detail]) =>
      detail ? [[`${place}, ${event} (formula)`, detail]] : [],
    );
  });
  if (kind === 'framesets') {
    all.push(['window title (formula)', 'the title of the window']);
  }
  const missing = all.filter(([heading]) => !names.has(heading.toLowerCase()));
  return unique(
    missing.map(([heading, detail]) => ({
      label: heading,
      detail,
      insert: `${gap}---- ${heading} ----\n`,
      filter: `---- ${heading} ----`,
      kind: 'heading',
      before: before.length,
      after: after.length,
    })),
  );
}

/** In the lines of framesets and outlines: how they begin, their properties and names. */
function inLines({ lines, line, before, after, names, invoked, kind }) {
  const parts = lineParts(before);
  const typed = parts.pop().trimStart();
  const [rest, ...others] = lineParts(after);
  const range = { before: typed.length, after: 0 };
  if (parts.length === 0) {
    const canBegin = /^\w*$/.test(typed) && after === '' && (typed !== '' || invoked);
    return (canBegin ? LINES[kind].begin : []).map(([label, detail, snippet]) => ({
      label,
      detail,
      insert: '',
      snippet,
      kind: 'heading',
      ...range,
    }));
  }
  const named = /^(\w+) "([^"]*)$/.exec(typed);
  if (named) {
    const known = named[1] === 'image' ? 'images' : (OPENS[named[1]] || [])[1];
    const close = rest.startsWith('"') ? '' : '"';
    return unique((names[known] || []).map((n) => ({ ...n, label: n.name }))).map((n) => ({
      label: n.name,
      detail: n.kind || named[1],
      insert: `${n.name.replace(/"/g, '""')}${close}`,
      kind: 'name',
      before: named[2].length,
      after: 0,
    }));
  }
  const target = /^(?:links )?opens? in (.*)$/.exec(typed);
  if (target) {
    const own = kind === 'framesets' ? linesOf(lines, kind).map((l) => l.name) : [];
    const known = (names.frames || []).map((frame) => frame.name);
    const all = [...own.filter((name) => name !== ''), ...known, ...USUAL_FRAMES];
    return unique(all.map((label) => ({ label }))).map(({ label }) => ({
      label,
      detail: own.includes(label)
        ? 'in this frameset'
        : known.includes(label)
          ? 'in a frameset of the database'
          : 'usual name',
      insert: asFrame(label),
      kind: 'name',
      before: target[1].length,
      after: rest.length,
    }));
  }
  if (typed.includes('"') || typed.includes('(')) {
    return [];
  }
  const isSet = /^\s*(rows|columns)\b/.test(before);
  const groups = LINES[kind][kind === 'outlines' ? 'entry' : isSet ? 'set' : 'frame'];
  const used = [...parts, ...others].map((part) => part.trim());
  // A color of the border is no width of it.
  const allNames = groups.flatMap((group) => Object.keys(group));
  const longest = (part) =>
    allNames
      .filter((n) => part === n.trim() || (/[ "(]$/.test(n) && part.startsWith(n)))
      .sort((a, b) => b.length - a.length)[0];
  const taken = new Set(used.map(longest));
  const sides = groups.includes(CAPTION) ? sidesOf(lines, line) : [];
  const fits = ([label]) => {
    const side = / at the (\w+)$/.exec(label);
    return !side || (sides.includes(side[1]) && (label.startsWith('arrows') || /top|bottom/.test(side[1])));
  };
  return groups
    .filter((group) => !Object.keys(group).some((name) => taken.has(name)))
    .flatMap((group) => Object.entries(group))
    .filter(fits)
    .map(([label, detail]) => ({
      label: label.trim().replace(/[ ]?["(]$/, ''),
      detail,
      insert: label,
      kind: 'type',
      ...range,
      after: rest.length,
    }));
}

/** The images in the text of a form or page, as they are in brackets. */
function imagesIn(lines) {
  const section = sectionsOf(lines).find((s) => s.name === 'text');
  const text = section ? lines.slice(section.first, section.end).join('\n') : '';
  return [...text.matchAll(/\[(image|computed image|embedded image): ([^\][]+)\]/g)].map(
    ([, kind, name]) => ({ kind, name }),
  );
}

/** The views and other elements in the text of a form or page, as they are in brackets. */
function embeddedIn(lines) {
  const section = sectionsOf(lines).find((s) => s.name === 'text');
  const text = section ? lines.slice(section.first, section.end).join('\n') : '';
  return [...text.matchAll(/\[((?:computed )?(?:view|outline|navigator|editor)|date picker|folder pane|file upload|group scheduler|link icon): ([^\][]+)\]/g)].map(
    ([, kind, name]) => ({ kind, name }),
  );
}

/** The hotspots in the text of a form or page, with what the list says about them. */
function hotspotsIn(lines) {
  const sections = sectionsOf(lines);
  const inside = (name) => {
    const section = sections.find((s) => s.name === name);
    return section ? lines.slice(section.first, section.end) : [];
  };
  const list = inside('hotspots');
  return [...inside('text').join('\n').matchAll(/\[hotspot ([\w-]+)\]/g)].map(([, name]) => {
    const line = list.find((l) => l.startsWith(`${name}:`)) || '';
    return { name, kind: line.slice(name.length + 1).trim() };
  });
}

/** The sections in the text of a form or page, with what the list says about them. */
function partsIn(lines) {
  const sections = sectionsOf(lines);
  const inside = (name) => {
    const section = sections.find((s) => s.name === name);
    return section ? lines.slice(section.first, section.end) : [];
  };
  const list = inside('sections');
  return [...inside('text').join('\n').matchAll(/\[section (s\d+)\]/g)].map(([, name]) => {
    const line = list.find((l) => l.startsWith(`${name}:`)) || '';
    return { name, kind: line.slice(name.length + 1).trim() };
  });
}

/** Computed texts, subforms, images, embedded elements and rules to add. Those with a formula get a section at the end. */
function newPieces({ lines, own, typed, isForm, listed }) {
  const last = lines.length - 1;
  const taken = piecesOf(lines).map(([place]) => place);
  const computed = (kind, place, begin, detail) => {
    let number = 1;
    while (taken.includes(`${place} ${begin}${number}`)) {
      number += 1;
    }
    const name = `${begin}${number}`;
    const gap = lines[last] === '' ? '\n' : '\n\n';
    const text = `${gap}---- ${place} ${name}, value (formula) ----\n""\n`;
    // An edit cannot be at the place where the suggestion is.
    const also = own < last ? { line: last, character: lines[last].length, text } : undefined;
    return { label: kind, detail, insert: `${kind}: ${name}]`, kind: 'type', later: true, also };
  };
  /** An element without a name of its own. */
  const control = (kind, detail, look) => {
    const names = embeddedIn(lines).filter((e) => e.kind === kind).map(({ name }) => name);
    let number = 1;
    while (names.includes(`${kind[0]}${number}`)) {
      number += 1;
    }
    const name = `${kind[0]}${number}`;
    const also = look !== undefined ? listed('embedded elements', `${kind} ${name}: ${look}`) : undefined;
    return { label: kind, detail, insert: `${kind}: ${name}]`, kind: 'type', later: true, also };
  };
  const items = [
    computed('computed', 'computed text', 'text', 'a text by a formula'),
    { label: 'image', detail: 'an image of the database', insert: 'image: ', kind: 'type', later: true, again: true },
    computed('computed image', 'computed image', 'image', 'an image whose name is computed'),
    { label: 'horizontal rule', detail: 'a line', insert: 'horizontal rule]', kind: 'type', later: true },
    { label: 'view', detail: 'an embedded view', insert: 'view: ', kind: 'type', later: true, again: true },
    { label: 'outline', detail: 'an embedded outline', insert: 'outline: ', kind: 'type', later: true, again: true },
    computed('computed view', 'computed view', 'view', 'an embedded view whose name is computed'),
    computed('computed outline', 'computed outline', 'outline', 'an embedded outline whose name is computed'),
    { label: 'navigator', detail: 'an embedded navigator', insert: 'navigator: ', kind: 'type', later: true },
    { label: 'editor', detail: 'a form for the document of an embedded view', insert: 'editor: ', kind: 'type', later: true, again: true },
    control('date picker', 'a calendar for a day'),
    control('file upload', 'a field for files in browsers'),
    control('folder pane', 'the views and folders of the database'),
    control('link icon', 'an icon that leads to a document, view or database', ''),
  ];
  if (isForm) {
    const detail = 'a subform whose name is computed';
    items.push(
      { label: 'subform', detail: 'a subform', insert: 'subform: ', kind: 'type', later: true, again: true },
      computed('computed subform', 'computed subform', 's', detail),
    );
  }
  return items.filter((item) => item.label.startsWith(typed));
}

/** After a `[` in the text of a form or page: fields and buttons that are not in it yet. */
function inText({ lines, line: own, before, after, sections, section, fields, names, isForm, canHaveHeader }) {
  const open = /\[([^\][]*)$/.exec(before);
  if (!open) {
    return [];
  }
  const typed = open[1];
  const rest = /^[^\][]*\]/.exec(after);
  const range = { before: typed.length, after: rest ? rest[0].length : 0 };
  const text = lines.slice(section.first, section.end).join('\n');
  // Tables and subforms are alone in their line, subforms also in a cell.
  const start = before.slice(0, before.length - typed.length);
  const isAlone = /^(\{[^}]*\})*\[$/.test(start);
  const isAloneInCell = /^(\|\|?(\{[^}]*\})? )?(\{[^}]*\})*\[$/.test(start) && /^[^\][]*\]?$/.test(after);
  const rule = /^horizontal rule: ?(.*)$/.exec(typed);
  if (rule) {
    const look = (rest ? rest[0].slice(0, -1) : after).replace(/\s+$/, '');
    return inList({ groups: RULE, value: rule[1], after: look });
  }
  const numbered = /^(image|view|outline|editor): /.exec(typed);
  if (numbered) {
    const [begin, what] = numbered;
    const place = { before: typed.length - begin.length, after: range.after };
    const all = what === 'image' ? imagesIn(lines) : embeddedIn(lines).filter(({ kind }) => kind === what);
    const taken = all.map((image) => image.name.toLowerCase());
    const old = (typed + (rest ? rest[0].slice(0, -1) : '')).slice(begin.length).toLowerCase();
    const list = what === 'editor' ? 'forms' : `${what}s`;
    return unique((names[list] || []).filter(({ name }) => !/[[\]]/.test(name)).map(({ name }) => {
      let own = name;
      for (let i = 2; own.toLowerCase() !== old && taken.includes(own.toLowerCase()); i += 1) {
        own = `${name} (${i})`;
      }
      return { label: name, detail: what, insert: `${own}]`, kind: 'name', ...place };
    }));
  }
  if (/^(\S+|date picker|file upload|folder pane|link icon): /.test(typed)) {
    if (!isForm || !isAloneInCell || !typed.startsWith('subform: ')) {
      return [];
    }
    const place = { before: typed.length - 'subform: '.length, after: range.after };
    return unique((names.subforms || []).map(({ name, kind }) => ({
      label: name,
      detail: kind || 'subform',
      insert: `${name}]`,
      kind: 'name',
      ...place,
    })));
  }
  const whole = typed + (rest ? rest[0].slice(0, -1) : '');
  const present = [...text.matchAll(/\[([^\][]*)\]/g)].map((m) => m[1]);
  const isPresent = (name) => !same(name, whole) && present.some((p) => same(p, name));
  const buttons = buttonsOf(lines);
  const isListed = (name) => [...fields, ...buttons].some((f) => same(f.name, name));

  /** Where the new line of a list belongs, in a new section if there is none. */
  const listed = (heading, text) => {
    const find = (name) => sections.find((s) => s.name === name);
    const list = find(heading);
    if (list) {
      let last = list.end;
      while (last > list.first && lines[last - 1].trim() === '') {
        last -= 1;
      }
      return { line: last - 1, character: lines[last - 1].length, text: `\n${text}` };
    }
    const before = {
      buttons: ['fields'],
      'embedded elements': ['images', 'buttons', 'fields'],
      hotspots: ['embedded elements', 'images', 'buttons', 'fields'],
      sections: ['hotspots', 'embedded elements', 'images', 'buttons', 'fields'],
    }[heading];
    const { end } = (before || []).map(find).find(Boolean) || section;
    if (end < lines.length) {
      return { line: end, character: 0, text: `---- ${heading} ----\n${text}\n\n` };
    }
    return own < end - 1 && lines[end - 1] === ''
      ? { line: end - 1, character: 0, text: `\n---- ${heading} ----\n${text}\n` }
      : undefined;
  };
  const line = (name, kind) => listed('fields', `${name}: ${kind}`);
  const isName = /^[\p{L}_$][\p{L}\d_$.]*$/u;
  const isNewHere = (f) => !isListed(f.name) && !isPresent(f.name);
  const shared = (isForm ? names.sharedFields || [] : []).filter(isNewHere);
  const isShared = (name) => shared.some((f) => same(f.name, name));
  const added = (isForm ? names.fields : []).filter((f) => isNewHere(f) && !isShared(f.name));
  const items = [
    ...buttons
      .filter((b) => !isPresent(b.name))
      .map((b) => ({ label: b.name, detail: `button: ${b.look}`, kind: 'function' })),
    ...(isForm ? fields : [])
      .filter((f) => !isPresent(f.name))
      .map((f) => ({ label: f.name, detail: f.kind, kind: 'field' })),
    ...shared.map(({ name }) => ({
      label: name,
      detail: 'new here: shared field',
      kind: 'field',
      later: true,
      also: line(name, 'shared'),
    })),
    ...added.map((f) => {
      const [type] = f.kind.split(', ');
      // One with choices would need its list.
      const isKnown = TYPES.includes(type) && type !== 'choices';
      const kind = `${isKnown ? type : 'text'}, editable`;
      const detail = `new here: ${kind}`;
      return { label: f.name, detail, kind: 'field', later: true, also: line(f.name, kind) };
    }),
  ];
  const isNew = !isListed(typed) && !isPresent(typed);
  // The label of a button can be any text, but `[name: …]` is something else.
  if (/^[^\s:](?:[^:]*[^\s:])?$/.test(typed) && isNew) {
    const also = listed('buttons', `${typed}:`);
    const label = `${typed} (button)`;
    const detail = 'a new button; it needs a section with its formula or script';
    items.push({ label, detail, insert: `${typed}]`, filter: typed, kind: 'function', later: true, also });
  }
  if (isForm && isName.test(typed) && isNew && !items.some((i) => same(i.label, typed))) {
    const detail = 'a new field: text, editable';
    items.push({ label: typed, detail, kind: 'field', also: line(typed, 'text, editable') });
  }
  const ended = /^end of [\w-]*$/.test(whole) ? whole : '';
  const isOpen = (hotspot) => !present.some((p) => p === `end of ${hotspot.name}` && p !== ended);
  const begun = hotspotsIn([...lines.slice(0, own), before]).filter(isOpen);
  items.push(...begun.reverse().map(({ name }) => ({
    label: `end of ${name}`,
    detail: 'the end of the hotspot',
    insert: `end of ${name}]`,
    kind: 'type',
  })));
  let number = 1;
  while (text.includes(`[hotspot h${number}]`) || text.includes(`[end of h${number}]`)) {
    number += 1;
  }
  // Notes ends a hotspot where another one begins.
  const possible = begun.length === 0 ? Object.entries(NEW_HOTSPOTS) : [];
  const created = possible.filter(([label]) => label.startsWith(typed));
  items.push(...created.map(([label, [detail, look]]) => ({
    label,
    detail,
    snippet: `hotspot h${number}]\${1:text}[end of h${number}]$0`,
    insert: `hotspot h${number}]text[end of h${number}]`,
    kind: 'type',
    later: true,
    also: listed('hotspots', `h${number}: ${look}`),
  })));
  items.push(...newPieces({ lines, own, typed, listed, isForm: isForm && isAloneInCell }));
  const endOfPart = /^end of section \w*$/.test(whole) ? whole : '';
  const openParts = partsIn([...lines.slice(0, own), before]).filter(
    ({ name }) => !present.some((p) => p === `end of section ${name}` && p !== endOfPart),
  );
  if (isAlone && /^\]?$/.test(after)) {
    items.push(...openParts.reverse().map(({ name }) => ({
      label: `end of section ${name}`,
      detail: 'the end of the section',
      kind: 'type',
    })));
    if ('section'.startsWith(typed)) {
      let number = 1;
      while (text.includes(`[section s${number}]`) || text.includes(`[end of section s${number}]`)) {
        number += 1;
      }
      items.push({
        label: 'section',
        detail: 'a new section that people can collapse',
        snippet: `section s${number}]\n\${1:text}\n[end of section s${number}]$0`,
        insert: `section s${number}]\ntext\n[end of section s${number}]`,
        kind: 'type',
        also: listed('sections', `s${number}: collapsed\n    title: Title`),
      });
    }
  }
  if (isAlone && 'table'.startsWith(typed) && /^\]?$/.test(after)) {
    const known = tableNames(lines.slice(section.first, section.end));
    let number = 1;
    while (known.includes(`table${number}`)) {
      number += 1;
    }
    items.push({
      label: 'table',
      detail: 'a new table with two rows and columns',
      insert: `table table${number}]\n|| \n| \n|| \n| \n[end of table]`,
      kind: 'type',
    });
  }
  const isOutside = cellsAround(lines, section.first, own) === 0;
  if (canHaveHeader && start === '[' && isOutside && !isPresent(HEADER_END) && own > section.first) {
    const detail = 'the lines above it stay when people scroll';
    items.push({ label: HEADER_END, detail, kind: 'type', later: true });
  }
  return unique(items).map((item) => ({ insert: `${item.label}]`, ...item, ...range }));
}

/** In the list of buttons: names, properties, and the lines below. */
function inButtons({ lines, line, before, after, sections, section, fields, invoked }) {
  const below = /^ +([^:]+): ?(.*)$/.exec(before);
  if (below) {
    const [, key, typed] = below;
    if (key === 'font') {
      const own = [`font own: ${typed}`];
      const items = inStyles({ lines: own, before: own[0], after, section: { first: 0, end: 1 } });
      return items.filter((item) => item.label !== 'system color');
    }
    return Object.entries(key === 'background' ? { ...COLORS, none: 'as the window' } : {}).map(
      ([label, detail]) => ({
        label,
        detail,
        insert: label,
        kind: 'type',
        before: typed.length,
        after: after.length,
      }),
    );
  }
  if (/^ +[\w ]*$/.test(before)) {
    let first = line;
    while (first > section.first && lines[first].startsWith(' ')) {
      first -= 1;
    }
    let end = line + 1;
    while (end < section.end && lines[end].startsWith(' ')) {
      end += 1;
    }
    const own = lines.slice(first + 1, end);
    return Object.entries(BUTTON_LINES)
      .filter(([label]) => !own.some((l) => l.trim().startsWith(`${label}:`)))
      .map(([label, detail]) => ({
        label,
        detail,
        insert: `    ${label}: `,
        filter: `    ${label}`,
        again: ['font', 'background'].includes(label),
        kind: 'type',
        before: before.length,
        after: after.length,
      }));
  }
  const look = /^\S.*: ?([^:]*)$/.exec(before);
  if (look) {
    const isOther = /\b(at least|as wide)\b|(^|, )[\d.]+(cm| characters) wide/.test(look[1] + after);
    const groups = BUTTON.filter((group) => !('1 line' in group && isOther));
    // Only one width is possible.
    const hasWidth = [...look[1].split(',').slice(0, -1), ...after.split(',').slice(1)];
    const isSet = hasWidth.some((part) => / wide\b/.test(part));
    return inList({
      groups: groups.filter((group) => group !== BUTTON_WIDTHS || !isSet),
      value: look[1],
      after,
    });
  }
  if (after !== '' || (before === '' && !invoked)) {
    return [];
  }
  const text = sections.find((s) => s.name === 'text');
  const inside = text ? lines.slice(text.first, text.end).join('\n') : '';
  const present = [...inside.matchAll(/\[([^\][:]+)\]/g)].map((m) => m[1]);
  const known = [...fields, ...buttonsOf(lines)];
  const missing = present.filter((name) => !known.some((f) => same(f.name, name)));
  return unique(
    missing.map((label) => ({
      label,
      detail: 'in the text, but not in this list',
      insert: `${label}: `,
      again: true,
      kind: 'function',
      before: before.length,
      after: 0,
    })),
  );
}

/** In the list of images: names, sizes and places, and the lines below. */
function inImages({ lines, line, before, after, sections, section, invoked }) {
  const below = /^ +([^:]+): ?(.*)$/.exec(before);
  if (below) {
    const [, key, typed] = below;
    if (key === 'caption font') {
      const own = [`font own: ${typed}`];
      return inStyles({ lines: own, before: own[0], after, section: { first: 0, end: 1 } });
    }
    const values = Object.hasOwn(IMAGE_LINES, key) ? IMAGE_LINES[key][1] : {};
    return Object.entries(values).map(([label, detail]) => ({
      label,
      detail,
      insert: label,
      kind: 'type',
      before: typed.length,
      after: after.length,
    }));
  }
  if (/^ +[\w ]*$/.test(before)) {
    let first = line;
    while (first > section.first && lines[first].startsWith(' ')) {
      first -= 1;
    }
    let end = line + 1;
    while (end < section.end && lines[end].startsWith(' ')) {
      end += 1;
    }
    const own = lines.slice(first + 1, end).map((l) => l.trim());
    const hasCaption = own.some((l) => l.startsWith('caption:'));
    return Object.entries(IMAGE_LINES)
      .filter(([label]) => !own.some((l) => l.startsWith(`${label}:`)))
      .filter(([label]) => hasCaption || !label.startsWith('caption '))
      .map(([label, [detail]]) => ({
        label,
        detail,
        insert: `    ${label}: `,
        filter: `    ${label}`,
        again: label.startsWith('caption '),
        kind: 'type',
        before: before.length,
        after: after.length,
      }));
  }
  const look = /^\S.*: ?([^:]*)$/.exec(before);
  if (look) {
    return inList({ groups: IMAGE, value: look[1], after });
  }
  if (after !== '' || (before === '' && !invoked)) {
    return [];
  }
  const listed = lines.slice(section.first, section.end).filter((_, i) => section.first + i !== line);
  const missing = imagesIn(lines).filter(({ name }) => !listed.some((l) => l.startsWith(`${name}:`)));
  return unique(missing.map(({ kind, name }) => ({
    label: name,
    detail: kind,
    insert: `${name}: `,
    again: true,
    kind: 'name',
    before: before.length,
    after: 0,
  })));
}

/** In the list of sections: their states, and the lines below. */
function inSections({ lines, line, before, after, section, invoked }) {
  let first = line;
  while (first > section.first && lines[first].startsWith(' ')) {
    first -= 1;
  }
  const below = /^ +([^:]+): ?(.*)$/.exec(before);
  if (below) {
    const [, key, typed] = below;
    if (key === 'title font') {
      const own = [`font own: ${typed}`];
      return inStyles({ lines: own, before: own[0], after, section: { first: 0, end: 1 } });
    }
    const values = Object.hasOwn(SECTION_LINES, key) ? SECTION_LINES[key][1] : {};
    const range = { kind: 'type', before: typed.length, after: after.length };
    return Object.entries(values).map(([label, detail]) => ({ label, detail, insert: label, ...range }));
  }
  if (/^ +[\w ]*$/.test(before)) {
    let end = line + 1;
    while (end < section.end && lines[end].startsWith(' ')) {
      end += 1;
    }
    const own = lines.slice(first + 1, end).map((l) => l.trim());
    return Object.entries(SECTION_LINES)
      .filter(([label]) => !own.some((l) => l.startsWith(`${label}:`)))
      .filter(([label]) => label !== 'title' || !lines[first].includes('title from a formula'))
      .map(([label, [detail, values]]) => ({
        label,
        detail,
        insert: `    ${label}: `,
        filter: `    ${label}`,
        again: label.endsWith(' font') || Object.keys(values).length > 0,
        kind: 'type',
        before: before.length,
        after: after.length,
      }));
  }
  const look = /^s\d+: ?(.*)$/.exec(before);
  if (look) {
    return inList({ groups: SECTION, value: look[1], after });
  }
  if (after !== '' || !/^\w*$/.test(before) || (before === '' && !invoked)) {
    return [];
  }
  const listed = lines.slice(section.first, section.end).filter((_, i) => section.first + i !== line);
  const missing = partsIn(lines).filter(({ name }) => !listed.some((l) => l.startsWith(`${name}:`)));
  return missing.map(({ name }) => ({
    label: name,
    detail: 'in the text',
    insert: `${name}: `,
    again: true,
    kind: 'name',
    before: before.length,
    after: 0,
  }));
}

/** In the list of embedded views and other elements: sizes and options, and the lines below. */
function inEmbedded({ lines, line, before, after, section, invoked, names }) {
  let first = line;
  while (first > section.first && lines[first].startsWith(' ')) {
    first -= 1;
  }
  const kindOf = /^(?:computed )?(view|outline|navigator|editor|date picker|folder pane|file upload|group scheduler|link icon) /.exec(lines[first]);
  const below = /^ +([^:]+): ?(.*)$/.exec(before);
  if (below && kindOf) {
    const [, key, typed] = below;
    const [, values] = Object.hasOwn(EMBEDDED_LINES[kindOf[1]], key) ? EMBEDDED_LINES[kindOf[1]][key] : [];
    if (values === undefined) {
      return [];
    }
    if (key === 'font' || key.endsWith(' font')) {
      const own = [`font own: ${typed}`];
      return inStyles({ lines: own, before: own[0], after, section: { first: 0, end: 1 } });
    }
    const range = { kind: 'type', before: typed.length, after: after.length };
    if (key.endsWith('image') && (key.endsWith('background image') || key === 'twistie image')) {
      if (/^"[^"]*",/.test(typed) && key !== 'twistie image') {
        return inList({ groups: [REPEATED], value: typed, after });
      }
      const images = unique((names.images || []).filter(({ name }) => !name.includes('"')).map(({ name }) => ({ label: name })));
      return images.map(({ label }) => ({ label, detail: 'image', insert: `"${label}"`, filter: `"${label}"`, ...range }));
    }
    if (key.endsWith(' frame')) {
      const all = [...(names.frames || []).map(({ name }) => name), ...USUAL_FRAMES];
      return unique(all.map((label) => ({ label }))).map(({ label }) => ({ label, detail: 'a frame', insert: label, ...range }));
    }
    return Object.entries(values).map(([label, detail]) => ({ label, detail, insert: label, ...range }));
  }
  if (/^ +[\w ]*$/.test(before) && kindOf) {
    let end = line + 1;
    while (end < section.end && lines[end].startsWith(' ')) {
      end += 1;
    }
    const own = lines.slice(first + 1, end).map((l) => l.trim());
    return Object.entries(EMBEDDED_LINES[kindOf[1]])
      .filter(([label]) => !own.some((l) => l.startsWith(`${label}:`)))
      .map(([label, [detail, values]]) => ({
        label,
        detail,
        insert: `    ${label}: `,
        filter: `    ${label}`,
        again: /(^| )(font|frame|image)$/.test(label) || Object.keys(values).length > 0,
        kind: 'type',
        before: before.length,
        after: after.length,
      }));
  }
  const look = /^\S.*: ?([^:]*)$/.exec(before);
  if (look) {
    return kindOf ? inList({ groups: EMBEDDED[kindOf[1]], value: look[1], after }) : [];
  }
  if (after !== '' || (before === '' && !invoked)) {
    return [];
  }
  const listed = lines.slice(section.first, section.end).filter((_, i) => section.first + i !== line);
  const all = embeddedIn(lines).map(({ kind, name }) => `${kind} ${name}`);
  const missing = all.filter((name) => !listed.some((l) => l.startsWith(`${name}:`)));
  return missing.map((label) => ({
    label,
    detail: 'in the text',
    insert: `${label}: `,
    again: true,
    kind: 'name',
    before: before.length,
    after: 0,
  }));
}

/** In the list of hotspots: their kinds, and the lines below. */
function inHotspots({ lines, line, before, after, section, invoked, names }) {
  let first = line;
  while (first > section.first && lines[first].startsWith(' ')) {
    first -= 1;
  }
  const isPopUp = /^[^:]+: *pop-up/.test(lines[first]);
  const range = { kind: 'type', before: before.length, after: after.length };
  if (/^ +[\w ]*$/.test(before)) {
    let end = line + 1;
    while (end < section.end && lines[end].startsWith(' ')) {
      end += 1;
    }
    const own = lines.slice(first + 1, end).map((l) => l.trim());
    return Object.entries(HOTSPOT_LINES)
      .filter(([label]) => (label === 'text' ? isPopUp : !own.some((l) => l.startsWith(`${label}:`))))
      .filter(([label]) => label !== 'frame' || !isPopUp)
      .filter(([label]) => label !== 'HTML id' || /^h\d+:/.test(lines[first]))
      .map(([label, detail]) => ({
        label,
        detail,
        insert: `    ${label}: `,
        filter: `    ${label}`,
        again: label === 'frame',
        ...range,
      }));
  }
  const frame = /^ +frame: ?(.*)$/.exec(before);
  if (frame) {
    const all = [...(names.frames || []).map(({ name }) => name), ...USUAL_FRAMES];
    return unique(all.map((label) => ({ label }))).map(({ label }) => ({
      label,
      detail: 'a frame',
      insert: label,
      ...range,
      before: frame[1].length,
    }));
  }
  if (before.startsWith(' ')) {
    return [];
  }
  const target = /^[\w-]+: ?link to (\w+) "([^"]*)$/.exec(before);
  if (target) {
    const [, kind, typed] = target;
    const list = Object.hasOwn(OPENS, kind) ? OPENS[kind][1] : undefined;
    const rest = /^[^"]*"/.exec(after);
    return unique((names[list] || []).filter(({ name }) => !name.includes('"')).map(({ name }) => ({ label: name }))).map(
      ({ label }) => ({
        label,
        detail: kind,
        insert: `${label}"`,
        kind: 'name',
        before: typed.length,
        after: rest ? rest[0].length : 0,
      }),
    );
  }
  const look = /^[\w-]+: ?(.*)$/.exec(before);
  if (look) {
    const items = inList({ groups: HOTSPOT, value: look[1], after, hasFirst: false });
    const isFirst = !look[1].includes(',');
    const isKind = (label) => Object.hasOwn(HOTSPOT[0], label);
    return items
      .filter(({ label }) => isKind(label) === isFirst && (label !== 'highlighted' || isPopUp))
      .map((item) => (item.label.endsWith(' "') ? { ...item, again: true } : item));
  }
  if (after !== '' || !/^[\w-]*$/.test(before) || (before === '' && !invoked)) {
    return [];
  }
  const listed = lines.slice(section.first, section.end).filter((_, i) => section.first + i !== line);
  const missing = hotspotsIn(lines).filter(({ name }) => !listed.some((l) => l.startsWith(`${name}:`)));
  return missing.map(({ name }) => ({
    label: name,
    detail: 'in the text',
    insert: `${name}: `,
    again: true,
    ...range,
    kind: 'name',
    after: 0,
  }));
}

/** In the list of tables: how each is shown, and the lines below. */
function inTables({ lines, line, before, after, sections, section, invoked }) {
  const below = /^ +([^:]+): ?(.*)$/.exec(before);
  if (below) {
    const [, key, typed] = below;
    if (key === 'tab font') {
      const own = [`font own: ${typed}`];
      const items = inStyles({ lines: own, before: own[0], after, section: { first: 0, end: 1 } });
      return items.filter((item) => item.label !== 'system color');
    }
    const values = Object.hasOwn(TABLE_LINES, key) ? TABLE_LINES[key][1] : {};
    return Object.entries(values).map(([label, detail]) => ({
      label,
      detail,
      insert: label,
      kind: 'type',
      before: typed.length,
      after: after.length,
    }));
  }
  if (/^ +[\w ,]*$/.test(before)) {
    let first = line;
    while (first > section.first && lines[first].startsWith(' ')) {
      first -= 1;
    }
    let end = line + 1;
    while (end < section.end && lines[end].startsWith(' ')) {
      end += 1;
    }
    const own = lines.slice(first + 1, end);
    return Object.entries(TABLE_LINES)
      .filter(([label]) => !own.some((l) => l.trim().startsWith(`${label}:`)))
      .map(([label, [detail, values]]) => ({
        label,
        detail,
        insert: `    ${label}: `,
        filter: `    ${label}`,
        again: label === 'tab font' || Object.keys(values).length > 0,
        kind: 'type',
        before: before.length,
        after: after.length,
      }));
  }
  const look = /^\S+: ?(.*)$/.exec(before);
  if (look) {
    return inList({ groups: TABLE, value: look[1], after });
  }
  if (after !== '' || !/^[\w-]*$/.test(before) || (before === '' && !invoked)) {
    return [];
  }
  const text = sections.find((s) => s.name === 'text');
  const names = tableNames(text ? lines.slice(text.first, text.end) : []);
  const own = lines.slice(section.first, section.end);
  return names
    .filter((name) => !own.some((l) => l.startsWith(`${name}:`)))
    .map((label) => ({
      label,
      detail: 'a new table in the text; without this line, it is as wide as the window',
      insert: `${label}: `,
      again: true,
      kind: 'type',
      before: before.length,
      after: 0,
    }));
}

/** The line of the text that ends the header area of a form, without its brackets. */
const HEADER_END = 'end of header area';
const BEGUN = /^(?:\{[^}]*\})*\[table ([\w-]+)\]\s*$/;

/** The names of the tables in the text. */
function tableNames(lines) {
  return lines.map((l) => BEGUN.exec(l)).filter(Boolean).map((m) => m[1]);
}

/** The number of cells in the first row of the table around a line, or 0. */
function cellsAround(lines, first, line) {
  const open = [];
  for (const text of lines.slice(first, line)) {
    const table = open[open.length - 1];
    if (BEGUN.test(text)) {
      open.push({ rows: 0, cells: 0 });
    } else if (/^\[end of table\]\s*$/.test(text)) {
      open.pop();
    } else if (table && /^\|\|?[>v]?(\{[^}]*\})?(\s|$)/.test(text)) {
      table.rows += text.startsWith('||') ? 1 : 0;
      table.cells += table.rows === 1 ? 1 : 0;
    }
  }
  const table = open.pop();
  return table ? Math.max(table.cells, 1) : 0;
}

/** At the beginning of a line in a table: a row, or the mark of a merged cell. */
function inCells({ lines, line, before, section, invoked }) {
  const count = cellsAround(lines, section.first, line);
  if (count === 0 || (before === '' && !invoked)) {
    return [];
  }
  const range = { before: before.length, after: 0 };
  const row = ['|| ', ...Array(count - 1).fill('| ')].join('\n');
  const items = [
    { label: '|| new row', detail: `${count} ${count === 1 ? 'cell' : 'cells'}`, insert: row },
  ];
  if (before !== '') {
    const merged = { '>': 'merged with the cell at the right', v: 'merged with the cell below' };
    for (const [mark, detail] of Object.entries(merged)) {
      items.push({ label: `${before}${mark}`, detail, insert: `${before}${mark}` });
    }
  }
  return items.map((item) => ({ ...item, kind: 'type', ...range }));
}

/** In the list of fields: names, types and kinds. */
function inFields({ lines, line, before, after, sections, fields, invoked, names, isForm }) {
  const match = /^(\S.*?): (.*)$/.exec(before);
  if (match) {
    const [, name, value] = match;
    const comma = value.indexOf(', ');
    const typed = comma < 0 ? value : value.slice(comma + 2);
    if (comma < 0) {
      const rest = /^[^,]*/.exec(after)[0].length;
      const hasKind = after.slice(rest).startsWith(', ');
      const range = { kind: 'type', before: typed.length, after: rest };
      const isShared = isForm && !hasKind && (names.sharedFields || []).some((f) => f.name === name);
      return [
        ...(isShared
          ? [{ label: 'shared', detail: 'the shared field with this name', insert: 'shared', ...range }]
          : []),
        ...TYPES.map((label) => ({
          label,
          insert: hasKind ? label : `${label}, `,
          again: !hasKind,
          ...range,
        })),
      ];
    }
    if (typed.includes(', ')) {
      return [];
    }
    const isRich = value.startsWith('rich text, ');
    const possible = isRich ? ['editable', 'computed'] : Object.keys(KINDS);
    return possible.map((label) => ({
      label,
      detail: KINDS[label],
      insert: label,
      kind: 'type',
      before: typed.length,
      after: /^[^,]*/.exec(after)[0].length,
    }));
  }
  if (/^ /.test(before)) {
    return belowField({ lines, line, before, after, names });
  }
  if (!/^[^\s:]*$/.test(before) || after !== '' || (before === '' && !invoked)) {
    return [];
  }
  const text = sections.find((s) => s.name === 'text');
  const inside = text ? lines.slice(text.first, text.end).join('\n') : '';
  const present = [...inside.matchAll(/\[([\p{L}_$][\p{L}\d_$.]*)\]/gu)].map((m) => m[1]);
  const missing = present.filter((name) => !fields.some((f) => same(f.name, name)));
  return unique(
    missing.map((label) => ({
      label,
      detail: 'in the text, but not in this list',
      insert: `${label}: `,
      again: true,
      kind: 'field',
      before: before.length,
      after: 0,
    })),
  );
}

/** The lines with the properties of a field, and their values. */
function belowField({ lines, line, before, after, names }) {
  let first = line;
  while (first > 0 && lines[first].startsWith(' ')) {
    first -= 1;
  }
  let end = line + 1;
  while (end < lines.length && lines[end].startsWith(' ')) {
    end += 1;
  }
  const kind = /^\S.*?: ([^,]*)/.exec(lines[first]);
  const type = kind ? kind[1].trim() : '';
  const own = lines.slice(first + 1, end);
  const hasSeveral = own.some((l) => /^ +options: /.test(l) && l.includes(SEVERAL));
  const canHave = (types) =>
    types === undefined || (types === SEVERAL ? hasSeveral : types.includes(type));
  const value = /^ +([^:]+): ?(.*)$/.exec(before);
  if (!value) {
    if (!/^ +[\w ]*$/.test(before)) {
      return [];
    }
    const isThere = (label) => label !== 'choice' && own.some((l) => l.trim().startsWith(`${label}:`));
    return Object.entries(FIELD_LINES)
      .filter(([label, [, types]]) => canHave(types) && !isThere(label))
      .map(([label, [detail]]) => ({
        label,
        detail,
        insert: `    ${label}: `,
        filter: `    ${label}`,
        again: Object.hasOwn(FIELD_LINES, label) && !/^(description|hint|HTML|choice$)/.test(label),
        kind: 'type',
        before: before.length,
        after: after.length,
      }));
  }
  const [, key, typed] = value;
  const alone = (words) =>
    Object.entries(words).map(([label, detail]) => ({
      label,
      detail,
      insert: label,
      kind: 'type',
      before: typed.length,
      after: after.length,
    }));
  const each = (words) => Object.entries(words).map(([label, detail]) => ({ [label]: detail }));
  switch (key) {
    case 'options': {
      const possible = Object.entries(FIELD_OPTIONS).filter(([, [, types]]) => canHave(types));
      const words = Object.fromEntries(possible.map(([label, [detail]]) => [label, detail]));
      return inList({ groups: each(words), value: typed, after });
    }
    case 'shown as': {
      const hasControl = own.some((l) => /^ +control:/.test(l));
      const groups = SHOWN_AS.filter((group) =>
        group === FIELD_BORDERS
          ? hasControl || !typed.startsWith('dialog list')
          : !('3 columns' in group) || /^(check|radio)/.test(typed),
      );
      return inList({ groups, value: typed, after, hasFirst: true });
    }
    case 'control': {
      if (/(^|, *)background [^,]*$/.test(typed)) {
        const color = /background ([^,]*)$/.exec(typed)[1];
        const rest = /^[^,]*/.exec(after)[0].length;
        return Object.entries(COLORS).map(([label, detail]) => ({
          label,
          detail,
          insert: label,
          kind: 'type',
          before: color.length,
          after: rest,
        }));
      }
      // The border of choices belongs to `shown as`.
      const groups = CONTROL.filter((group) => type !== 'choices' || group !== FIELD_BORDERS);
      return inList({ groups, value: typed, after });
    }
    case 'typed separators':
      return inList({ groups: each(SEPARATORS), value: typed, after });
    case 'shown separator':
      return alone({ ...SEPARATORS, none: '' });
    case 'numbers':
      return inNumbers(typed, after);
    case 'dates':
      return inList({ groups: DATES, value: typed, after });
    case 'chosen from': {
      const views = Object.fromEntries(
        (names.views || []).map((view) => [`view "${view.name}", column 1`, 'of this database']),
      );
      return alone({ ...CHOSEN_FROM, ...views });
    }
    default:
      return [];
  }
}

/** New columns, and the properties of a column. */
function inColumns({ lines, line, before, after, section, invoked, shared, names }) {
  const copy = /^column \d+: [^\s"(]* ?\((s[^,]*)?$/.exec(before);
  const copies = shared.map(({ name }) => [`shared column ${name}`, 'a copy of this column']);
  if (copy && /^[^,]*$/.test(after)) {
    const typed = copy[1] || '';
    const found = copies.map(([label, detail]) => ({
      label,
      detail,
      insert: after.endsWith(')') ? label : `${label})`,
      kind: 'type',
      before: typed.length,
      after: after.replace(/\)$/, '').length,
    }));
    const isEmpty = typed === '' && /^\)?$/.test(after);
    const width = { label: 'width 10', detail: 'in characters', insert: 'width 10' };
    return isEmpty ? [{ ...width, kind: 'type', before: 0, after: 0 }, ...found] : found;
  }
  const inside = /^column \d+: .*\((width [\d.]*(?:, .*)?|w?i?d?t?h?)$/.exec(before);
  if (inside) {
    const parts = inside[1].split(', ');
    const typed = parts.pop();
    if (parts.length === 0) {
      const insert = 'width 10';
      const item = { label: insert, detail: 'in characters', insert, kind: 'type' };
      const isEmpty = !/ /.test(typed) && /^\)?$/.test(after);
      return isEmpty ? [{ ...item, before: typed.length, after: 0 }] : [];
    }
    const rest = /^[^,)]*/.exec(after)[0];
    const others = after.slice(rest.length).replace(/\)$/, '').split(', ');
    const used = [...parts, ...others].map((p) => p.trim());
    const isSorted = used.includes('ascending') || used.includes('descending');
    const isClicked = used.some((name) => name.startsWith('click '));
    // A click can sort by one more column.
    const names = lines.slice(section.first, section.end).flatMap((other, i) => {
      const name = /^column \d+: ([^\s",(]+)( "|  ?\(width)/.exec(other);
      return name && section.first + i !== line ? [name[1]] : [];
    });
    const second = names.flatMap((name) => [
      [`then by ${name} ascending`, 'after a click, for rows with the same value'],
      [`then by ${name} descending`, 'after a click, for rows with the same value'],
    ]);
    // The name of a shared column can contain anything, so it is always the last one.
    const isLast = others.every((name) => name === '');
    const formulas = isLast && !used.some((name) => /shared column /.test(name)) ? shared : [];
    const hasSecond = !isClicked || used.some((name) => name.startsWith('then by '));
    return COLUMN.filter((group) => !Object.keys(group).some((name) => used.includes(name)))
      .flatMap((group) => Object.entries(group))
      .filter(([name]) => !FOR_SORTING.includes(name) || isSorted)
      .concat(hasSecond ? [] : second)
      .concat(formulas.map(({ name }) => [`formula of shared column ${name}`, 'only its formula']))
      .map(([label, detail]) => ({
        label,
        detail,
        insert: label,
        kind: 'type',
        before: typed.length,
        after: rest.length,
      }));
  }
  const link = /^  (names|twistie image|click opens): ?(.*)$/.exec(before);
  if (link) {
    return inLink({ name: link[1], value: link[2], after, names });
  }
  const look = /^  (title font|font|numbers|dates): ?(.*)$/.exec(before);
  if (look) {
    return inLook({ lines, name: look[1], value: look[2], after });
  }
  if (/^ {1,3}[a-z ]*$/.test(before) && after === '') {
    let first = line;
    while (first > section.first && !lines[first].startsWith('column ')) {
      first -= 1;
    }
    let end = line + 1;
    while (end < section.end && !lines[end].startsWith('column ')) {
      end += 1;
    }
    const own = lines.slice(first, end);
    return Object.entries(COLUMN_LINES)
      .filter(([label]) => !own.some((l) => l.startsWith(`  ${label}:`)))
      .map(([label, detail]) => ({
        label,
        detail,
        insert: label === 'hidden when' ? `  ${label}:\n    ` : `  ${label}: `,
        filter: `  ${label}`,
        again: label !== 'hidden when',
        kind: 'heading',
        before: before.length,
        after: 0,
      }));
  }
  if (!/^\w*$/.test(before) || after !== '' || (before === '' && !invoked)) {
    return [];
  }
  const count = lines.slice(section.first, line).filter((l) => /^column \d+:/.test(l)).length;
  const added = copies.map(([name, detail]) => ({
    label: `column ${count + 1}: (${name})`,
    detail,
    insert: `column ${count + 1}: (${name})`,
    kind: 'heading',
    before: before.length,
    after: 0,
  }));
  return [
    {
      label: 'column',
      detail: 'a new column',
      snippet: `column ${count + 1}: "\${1:Title}" (width \${2:10})\n    \${0:Formula}`,
      insert: '',
      kind: 'heading',
      before: before.length,
      after: 0,
    },
    ...added,
  ];
}

/** Below a column: how names look, an image, or the view that a click on the title opens. */
function inLink({ name, value, after, names }) {
  if (name === 'names') {
    return inList({ groups: NAMES_OF_PEOPLE, value, after });
  }
  const range = { kind: 'name', before: value.length, after: after.length };
  if (name === 'click opens') {
    return unique(
      (names.views || []).map((view) => ({
        label: view.name,
        detail: view.kind,
        insert: view.name,
        ...range,
      })),
    );
  }
  const [, images] = withImages(['', { [FROM_FORMULA]: '' }, ''], names);
  return withFormulaBelow(
    Object.keys(images).map((label) => ({ label, detail: '', insert: label, ...range })),
  );
}

/** Below a column: the name of a font, or how numbers and dates look. */
function inLook({ lines, name, value, after }) {
  if (name.endsWith('font')) {
    return stylesOf(lines)
      .filter((style) => style.kind === 'font')
      .map((style) => ({
        label: style.name,
        detail: style.look,
        insert: style.name,
        kind: 'type',
        before: value.length,
        after: after.length,
      }));
  }
  const isNumbers = name === 'numbers';
  return isNumbers ? inNumbers(value, after) : inList({ groups: DATES, value, after });
}

function inNumbers(value, after) {
  // The general format has no fixed number of decimals, and each other one needs it.
  const isGeneral = /^general\b/.test(value);
  const groups = NUMBERS.filter((group) => !(isGeneral && '2 decimals' in group));
  return inList({ groups, value, after, hasFirst: true }).map((item) => {
    const needs = Object.hasOwn(NUMBERS[0], item.label) && item.label !== 'general';
    return needs && after === '' ? { ...item, insert: `${item.insert}, 2 decimals` } : item;
  });
}

/**
 * The next word of a list. Of each group, one word is possible; with `hasFirst`, the list
 * begins with one of the first group.
 */
function inList({ groups, value, after, hasFirst = false }) {
  // Commas in quotation marks do not count.
  const split = (text) => text.match(/(?:"[^"]*"?|[^",])+/g) || [''];
  const parts = split(value.endsWith(',') ? `${value} ` : value);
  const typed = parts.pop().replace(/^ /, '');
  const rest = split(after)[0];
  const isAtEnd = after.startsWith(',') || after === '';
  const used = [...parts, ...split(isAtEnd ? after : after.slice(rest.length))]
    .map((part) => part.trim())
    .filter((part) => part !== '');
  const start = (word) => word.replace(/ ".*"$/, ' "');
  // With a number or a color, others of the same kind count too.
  const same = (word) => {
    const end = /^\d[\d.]*(?:cm|%)?( .*)$/.exec(word);
    const first = /^(background )/.exec(word);
    return (part) =>
      part === word ||
      (end && /^\d/.test(part) && part.endsWith(end[1].replace(/^ characters/, ''))) ||
      (first && part.startsWith(first[1])) ||
      (word.endsWith('"') && part.startsWith(start(word)));
  };
  const isUsed = (word) => used.some(same(word));
  return groups
    .filter((group, i) => !hasFirst || (parts.length === 0) === (i === 0))
    .filter((group) => !Object.keys(group).some(isUsed))
    .flatMap((group) => Object.entries(group))
    .map(([label, detail]) => ({
      label,
      detail,
      insert: value.endsWith(',') ? ` ${label}` : label,
      kind: 'type',
      before: typed.length,
      after: isAtEnd ? 0 : rest.length,
    }));
}

/** The function whose arguments the cursor is in. */
function signature({ language, lines, line, character }) {
  const formula = findFormula({ language, lines, line });
  if (!formula) {
    return undefined;
  }
  const text = [...lines.slice(formula.first, line), lines[line].slice(0, character)].join('\n');
  const state = scan(text);
  const call = [...state.calls].reverse().find((c) => c.name !== '');
  const name = call && functionNames.get(call.name.toUpperCase());
  if (!name || state.inside === 'remark') {
    return undefined;
  }
  const parameters = parametersOf(name) || [];
  const more = parameters.indexOf('…');
  const active = more >= 0 && call.argument > more ? more : call.argument;
  return {
    label: titleOf(name),
    documentation: HELP[name] && HELP[name][1],
    parameters,
    active,
  };
}

module.exports = { suggest, signature, scan, parametersOf, sectionsOf, findFormula, nameKind, linesOf };
