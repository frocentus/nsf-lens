'use strict';
// The objects of Notes and of browsers that scripts use most. This is a choice for
// suggestions, not a list of all.

/** `name(arguments): type` for each member; without parentheses, it is a property. */
const members = (text) =>
  Object.fromEntries(
    text
      .split(';')
      .map((part) => part.trim())
      .filter((part) => part !== '')
      .map((part) => {
        const [, name, parameters, type] = /^([\w@$]+)(?:\((.*)\))?(?:: ([\w.[\]]+))?$/.exec(part);
        const list = parameters === undefined ? undefined : parameters.split(', ').filter((p) => p !== '');
        return [name, { parameters: list, type }];
      }),
  );

const DOCUMENT_ITEMS = `
  getItemValue(item): java.util.Vector; getItemValueDouble(item): double;
  getItemValueInteger(item): int; getItemValueString(item): string; hasItem(item): boolean;
  removeItem(item)`;

/** The classes of server JavaScript. */
const SERVER = {
  NotesXspDocument: members(`
    ${DOCUMENT_ITEMS}; getAttachmentList(field): java.util.List; getItemValueDateTime(item): NotesDateTime; getDocument(applyChanges): NotesDocument;
    getForm(): string; getItemValueArray(item): Array; getItemValueDate(item): Date; getNoteID(): string;
    getParentDatabase(): NotesDatabase; getParentId(): string; getValue(item): any; isEditable(): boolean; isNewNote(): boolean;
    isResponse(): boolean; removeAttachment(field, name): boolean; replaceItemValue(item, value);
    save(): boolean; setValue(item, value)`),
  NotesDocument: members(`
    ${DOCUMENT_ITEMS}; appendItemValue(item, value): NotesItem;
    computeWithForm(allItems, raiseError): boolean; copyAllItems(document, replace); copyItem(item, name): NotesItem;
    copyToDatabase(database): NotesDocument; createReplyMessage(toAll): NotesDocument;
    createRichTextItem(item): NotesRichTextItem; getAttachment(name): NotesEmbeddedObject;
    getAuthors(): java.util.Vector; getColumnValues(): java.util.Vector; getCreated(): NotesDateTime;
    getEmbeddedObjects(): java.util.Vector; getFirstItem(item): NotesItem; getItemValueDateTimeArray(item): java.util.Vector; getItems(): java.util.Vector;
    getLastModified(): NotesDateTime; getMIMEEntity(item): NotesMIMEEntity; getNoteID(): string;
    getParentDatabase(): NotesDatabase; getParentDocumentUNID(): string; getResponses(): NotesDocumentCollection;
    getUniversalID(): string; isDeleted(): boolean; isNewNote(): boolean; isResponse(): boolean; isValid(): boolean;
    makeResponse(document); markRead(); markUnread(); putInFolder(folder, create); recycle(); remove(force): boolean;
    removeFromFolder(folder); removePermanently(force): boolean; replaceItemValue(item, value): NotesItem;
    save(force, createResponse, markRead): boolean; send(attachForm, recipients); sign()`),
  NotesDatabase: members(`
    createDocument(): NotesDocument; createDocumentCollection(): NotesDocumentCollection;
    FTSearch(query, most): NotesDocumentCollection; getACL(): NotesACL; getAgent(name): NotesAgent;
    getAgents(): java.util.Vector; getAllDocuments(): NotesDocumentCollection; getCreated(): NotesDateTime;
    getCurrentAccessLevel(): int; getDocumentByID(noteID): NotesDocument; getDocumentByUNID(universalID): NotesDocument;
    getFileName(): string; getFilePath(): string; getForm(name): NotesForm; getForms(): java.util.Vector;
    getLastModified(): NotesDateTime; getParent(): NotesSession;
    getProfileDocument(form, key): NotesDocument; getReplicaID(): string; getServer(): string; getTitle(): string;
    getView(name): NotesView; getViews(): java.util.Vector; isFTIndexed(): boolean; isOpen(): boolean;
    queryAccess(name): int; queryAccessRoles(name): java.util.Vector; recycle();
    search(formula, since, most): NotesDocumentCollection; updateFTIndex(create)`),
  NotesSession: members(`
    createDateTime(date): NotesDateTime; createName(name): NotesName; createStream(): NotesStream;
    evaluate(formula, document): java.util.Vector; getCommonUserName(): string; getCurrentDatabase(): NotesDatabase;
    getDatabase(server, path): NotesDatabase; getDbDirectory(server): NotesDbDirectory;
    getEffectiveUserName(): string; getEnvironmentString(name): string; getNotesVersion(): string;
    getPlatform(): string; getServerName(): string; getUserName(): string; getUserNameList(): java.util.Vector;
    isConvertMIME(): boolean; isOnServer(): boolean; setConvertMIME(convert)`),
  NotesView: members(`
    createViewNav(): NotesViewNavigator; createViewNavFromCategory(category): NotesViewNavigator;
    FTSearch(query, most): int; getAliases(): java.util.Vector; getAllDocumentsByKey(key, exact): NotesDocumentCollection;
    getAllEntries(): NotesViewEntryCollection; getAllEntriesByKey(key, exact): NotesViewEntryCollection;
    getColumnNames(): java.util.Vector; getColumns(): java.util.Vector; getDocumentByKey(key, exact): NotesDocument;
    getEntryByKey(key, exact): NotesViewEntry; getEntryCount(): int; getFirstDocument(): NotesDocument;
    getLastDocument(): NotesDocument; getName(): string; getNextDocument(document): NotesDocument;
    getNthDocument(number): NotesDocument; getParent(): NotesDatabase; getPrevDocument(document): NotesDocument;
    getSelectionFormula(): string; isAutoUpdate(): boolean; recycle(); refresh(); setAutoUpdate(update)`),
  NotesViewEntry: members(`
    getChildCount(): int; getColumnValues(): java.util.Vector; getDocument(): NotesDocument; getIndentLevel(): int;
    getNoteID(): string; getPosition(separator): string; getSiblingCount(): int; getUniversalID(): string;
    isCategory(): boolean; isConflict(): boolean; isDocument(): boolean; isTotal(): boolean; isValid(): boolean;
    recycle(); setPreferJavaDates(prefer)`),
  NotesXspViewEntry: members(`
    getChildCount(): int; getColumnIndentLevel(): int; getColumnValue(name): any; getColumnValues(): java.util.Vector;
    getDocument(): NotesDocument; getIndentLevel(): int; getNoteID(): string; getOpenPageURL(page, readOnly): string;
    getPosition(separator): string; getUniversalID(): string; isCategory(): boolean; isDocument(): boolean;
    isExpanded(): boolean; isSelected(): boolean`),
  NotesViewEntryCollection: members(`
    contains(entry): boolean; deleteEntry(entry); FTSearch(query, most); getCount(): int; getFirstEntry(): NotesViewEntry;
    getLastEntry(): NotesViewEntry; getNextEntry(entry): NotesViewEntry; getNthEntry(number): NotesViewEntry;
    getParent(): NotesView; getPrevEntry(entry): NotesViewEntry; putAllInFolder(folder, create); recycle();
    removeAll(force); stampAll(item, value)`),
  NotesViewNavigator: members(`
    getChild(): NotesViewEntry; getCount(): int; getCurrent(): NotesViewEntry; getFirst(): NotesViewEntry;
    getFirstDocument(): NotesViewEntry; getLast(): NotesViewEntry; getNext(entry): NotesViewEntry;
    getNextCategory(): NotesViewEntry; getNextDocument(): NotesViewEntry; getNextSibling(): NotesViewEntry;
    getNth(number): NotesViewEntry; getParent(): NotesViewEntry; getPrev(): NotesViewEntry; gotoFirst(): boolean;
    gotoNext(): boolean; recycle(); setBufferMaxEntries(count)`),
  NotesDocumentCollection: members(`
    addDocument(document); contains(document): boolean; deleteDocument(document); FTSearch(query, most);
    getCount(): int; getFirstDocument(): NotesDocument; getLastDocument(): NotesDocument;
    getNextDocument(document): NotesDocument; getNthDocument(number): NotesDocument; getParent(): NotesDatabase;
    getPrevDocument(document): NotesDocument; putAllInFolder(folder, create); recycle(); removeAll(force);
    removeAllFromFolder(folder); stampAll(item, value)`),
  NotesItem: members(`
    abstractText(most, dropVowels, useDictionary): string; appendToTextList(text); containsValue(value): boolean;
    getDateTimeValue(): NotesDateTime; getName(): string; getParent(): NotesDocument; getText(most): string;
    getType(): int; getValueString(): string; getValues(): java.util.Vector; isSummary(): boolean; recycle(); remove();
    setAuthors(isAuthors); setNames(isNames); setReaders(isReaders); setSummary(isSummary); setValueString(text);
    setValues(values)`),
  NotesRichTextItem: members(`
    addNewLine(count, newParagraph); addPageBreak(); addTab(count); appendDocLink(document, comment);
    appendRTItem(item); appendStyle(style); appendTable(rows, columns); appendText(text);
    embedObject(type, class, source, name): NotesEmbeddedObject; getEmbeddedObject(name): NotesEmbeddedObject;
    getEmbeddedObjects(): java.util.Vector; getFormattedText(tabsStripped, lineLength, most): string;
    getUnformattedText(): string; recycle(); update()`),
  NotesDateTime: members(`
    adjustDay(count); adjustHour(count); adjustMinute(count); adjustMonth(count); adjustYear(count);
    getDateOnly(): string; getGMTTime(): string; getLocalTime(): string; getTimeOnly(): string; getTimeZone(): int;
    recycle(); setAnyDate(); setAnyTime(); setLocalTime(time); setNow(); timeDifference(time): int;
    toJavaDate(): Date`),
  NotesName: members(`
    getAbbreviated(): string; getCanonical(): string; getCommon(): string; getCountry(): string; getGiven(): string;
    getOrganization(): string; getOrgUnit1(): string; getSurname(): string; isHierarchical(): boolean; recycle()`),
  NotesAgent: members(`
    getComment(): string; getLastRun(): NotesDateTime; getName(): string; getOwner(): string; isEnabled(): boolean;
    recycle(); run(noteID); runOnServer(noteID): int; runWithDocumentContext(document)`),
  NotesACL: members(`
    createACLEntry(name, level): NotesACLEntry; getEntry(name): NotesACLEntry; getFirstEntry(): NotesACLEntry;
    getNextEntry(entry): NotesACLEntry; getRoles(): java.util.Vector; recycle(); save()`),
  NotesACLEntry: members(`
    getLevel(): int; getName(): string; getRoles(): java.util.Vector; isRoleEnabled(role): boolean; recycle();
    setLevel(level)`),
  NotesDbDirectory: members(`
    getFirstDatabase(type): NotesDatabase; getNextDatabase(): NotesDatabase; openDatabase(path): NotesDatabase;
    openDatabaseByReplicaID(replicaID): NotesDatabase; openMailDatabase(): NotesDatabase; recycle()`),
  NotesEmbeddedObject: members(`
    extractFile(path); getFileSize(): int; getName(): string; getSource(): string; getType(): int; recycle(); remove()`),
  NotesForm: members(`
    getAliases(): java.util.Vector; getFields(): java.util.Vector; getName(): string; isSubForm(): boolean; recycle()`),
  NotesMIMEEntity: members(`
    createChildEntity(): NotesMIMEEntity; getContentAsText(): string; getContentType(): string;
    getFirstChildEntity(): NotesMIMEEntity; getNextSibling(): NotesMIMEEntity; recycle()`),
  NotesStream: members(`
    close(); getBytes(): int; open(path, charset): boolean; readText(): string; recycle(); truncate(); writeText(text): int`),
  XSPContext: members(`
    getLocale(): java.util.Locale; getProperty(name, default): string; getSessionProperty(name): string;
    getSubmittedValue(): string; getUrl(): XSPUrl; getUrlParameter(name): string; getUser(): any;
    getUserAgent(): XSPUserAgent; isDirectionLTR(): boolean; isDirectionRTL(): boolean; isRunningContext(name): boolean; redirectToHome(); redirectToPage(page, redirect);
    redirectToPrevious(); reloadPage(); setSessionProperty(name, value)`),
  XSPUrl: members(`
    getAddress(): string; getHost(): string; getParameter(name): string; getPath(): string; getPort(): int;
    getQueryString(): string; getScheme(): string; hasParameter(name): boolean; removeParameter(name);
    setParameter(name, value)`),
  XSPUserAgent: members(`
    getBrowser(): string; getBrowserVersion(): string; getUserAgent(): string; isChrome(): boolean; isFirefox(): boolean;
    isIE(version, orLater): boolean; isSafari(): boolean`),
  'java.util.Map': members(`
    clear(); containsKey(key): boolean; get(key): any; isEmpty(): boolean; keySet(): java.util.Set; put(key, value): any;
    remove(key): any; size(): int`),
  'java.util.Vector': members(`
    add(value): boolean; contains(value): boolean; elementAt(place): any; firstElement(): any; get(place): any;
    indexOf(value): int; isEmpty(): boolean; lastElement(): any; remove(value): boolean; size(): int; toArray(): Array`),
  'java.util.List': members(`
    add(value): boolean; contains(value): boolean; get(place): any; indexOf(value): int; isEmpty(): boolean;
    remove(value): boolean; size(): int; toArray(): Array`),
  FacesContext: members(`
    addMessage(client, message); getApplication(): any; getExternalContext(): any; getViewRoot(): any;
    renderResponse(); responseComplete()`),
};

/** What is always there on the server. */
const SERVER_OBJECTS = {
  ...members(`
    applicationScope: java.util.Map; compositeData: java.util.Map; context: XSPContext;
    cookie: java.util.Map; currentDocument: NotesXspDocument; database: NotesDatabase; facesContext: FacesContext;
    param: java.util.Map; requestScope: java.util.Map; session: NotesSession; sessionAsSigner: NotesSession;
    sessionScope: java.util.Map; view: any; viewScope: java.util.Map`),
  ...members('getClientId(id): string; getComponent(id): any; importPackage(package); print(text)'),
};

/** The functions of formulas that the server has, with their usual arguments. */
const AT_FUNCTIONS = members(`
  @Abs(number): double; @Abstract(keywords, most, start, text): string; @Adjust(time, years, months, days, hours, minutes, seconds): Date;
  @AttachmentLengths(): any; @AttachmentNames(): any; @Attachments(): int; @Author(): any; @Begins(text, part): int;
  @Char(code): string; @ClientType(): string; @Contains(text, part): int; @Count(list): int; @Created(): Date;
  @Date(time): Date; @Day(time): int; @DbColumn(database, view, column): Array; @DbLookup(database, view, key, column): any;
  @DbName(): any; @DbTitle(): string; @Do(values): any; @Elements(list): int; @Ends(text, part): int; @Error(): any;
  @Explode(text, separators): any; @Failure(message): string; @False(): int; @GetField(name): any; @Hour(time): int;
  @If(condition, value, otherwise): any; @Implode(list, separator): string; @Integer(number): double; @IsError(value): boolean;
  @IsMember(value, list): int; @IsNewDoc(): int; @IsNotMember(value, list): int; @IsNull(value): boolean;
  @IsNumber(value): boolean; @IsResponseDoc(): int; @IsText(value): boolean; @IsTime(value): boolean;
  @Left(text, part): string; @LeftBack(text, part): string; @Length(text): int; @List(values): any; @LowerCase(text): string;
  @Max(a, b): double; @Member(value, list): int; @Middle(text, start, count): string; @MiddleBack(text, start, count): string;
  @Min(a, b): double; @Minute(time): int; @Modified(): Date; @Modulo(number, divisor): double; @Month(time): int;
  @Name(action, name): string; @NewLine(): string; @No(): int; @Now(): Date; @ProperCase(text): string;
  @Random(): double; @Repeat(text, count): string; @Replace(list, from, to): any; @ReplaceSubstring(text, from, to): string;
  @ReplicaID(): string; @Return(value); @Right(text, part): string; @RightBack(text, part): string;
  @Round(number, factor): double; @Second(time): int; @SetField(name, value); @Subset(list, count): any; @Success(): int;
  @Sum(numbers): double; @Text(value, format): string; @TextToNumber(text): double; @TextToTime(text): Date;
  @Time(time): Date; @Today(): Date; @Tomorrow(): Date; @Trim(text): string; @True(): int; @Unique(list): any;
  @UpperCase(text): string; @UserName(): string; @Weekday(time): int; @Word(text, separator, number): string;
  @Year(time): int; @Yes(): int; @Yesterday(): Date`);

/** The objects of browsers. */
const BROWSER = {
  Document: members(`
    addEventListener(event, listener); body: HTMLElement; cookie: string; createElement(name): HTMLElement;
    documentElement: HTMLElement; forms: HTMLFormElement[]; getElementById(id): HTMLElement;
    getElementsByClassName(name): HTMLElement[]; getElementsByName(name): HTMLElement[];
    getElementsByTagName(name): HTMLElement[]; location: Location; querySelector(selector): HTMLElement;
    querySelectorAll(selector): HTMLElement[]; readyState: string; referrer: string; title: string; URL: string`),
  Window: members(`
    alert(text); clearInterval(timer); clearTimeout(timer); close(); confirm(text): boolean; document: Document; focus();
    history: History; location: Location; name: string; navigator: Navigator; open(address, name, features): Window;
    opener: Window; parent: Window; print(); prompt(text, default): string; setInterval(action, milliseconds): number;
    setTimeout(action, milliseconds): number; top: Window`),
  Location: members(`
    assign(address); hash: string; host: string; hostname: string; href: string; pathname: string; protocol: string;
    reload(); replace(address); search: string`),
  History: members('back(); forward(); go(steps); length: number'),
  Navigator: members('appName: string; appVersion: string; language: string; userAgent: string'),
  HTMLFormElement: members(`
    action: string; elements: HTMLElement[]; length: number; method: string; name: string; reset(); submit();
    target: string`),
  HTMLElement: members(`
    addEventListener(event, listener); appendChild(element): HTMLElement; blur(); checked: boolean; className: string;
    click(); disabled: boolean; focus(); form: HTMLFormElement; getAttribute(name): string; id: string;
    innerHTML: string; name: string; options: HTMLOptionElement[]; parentNode: HTMLElement; readOnly: boolean;
    removeChild(element): HTMLElement; select(); selectedIndex: number; setAttribute(name, value); style: any;
    textContent: string; type: string; value: string`),
  HTMLOptionElement: members('index: number; selected: boolean; text: string; value: string'),
};

/** What `form.Name` is; the editor does not know that. */
BROWSER.Field = BROWSER.HTMLElement;

const BROWSER_OBJECTS = {
  ...members('document: Document; history: History; location: Location; navigator: Navigator; window: Window'),
  ...members('alert(text); confirm(text): boolean; prompt(text, default): string; setTimeout(action, milliseconds): number'),
};

/** Arguments with the name of something in the database, counted from 0. */
const NAMED = {
  '@DbLookup': { 1: 'views', 3: 'fields' },
  '@DbColumn': { 1: 'views' },
  '@GetField': { 0: 'fields' },
  '@SetField': { 0: 'fields' },
  getAgent: { 0: 'agents' },
  getForm: { 0: 'forms' },
  getProfileDocument: { 0: 'forms' },
  getView: { 0: 'views' },
  putInFolder: { 0: 'views' },
  removeFromFolder: { 0: 'views' },
  appendItemValue: { 0: 'fields' },
  copyItem: { 0: 'fields' },
  createRichTextItem: { 0: 'fields' },
  getAttachmentList: { 0: 'fields' },
  getFirstItem: { 0: 'fields' },
  getItemValue: { 0: 'fields' },
  getItemValueArray: { 0: 'fields' },
  getItemValueDate: { 0: 'fields' },
  getItemValueDateTime: { 0: 'fields' },
  getItemValueDouble: { 0: 'fields' },
  getItemValueInteger: { 0: 'fields' },
  getItemValueString: { 0: 'fields' },
  hasItem: { 0: 'fields' },
  removeItem: { 0: 'fields' },
  replaceItemValue: { 0: 'fields' },
  getElementsByName: { 0: 'fields' },
  getElementById: { 0: 'fields' },
};

const KEYWORDS = [
  'break', 'case', 'catch', 'continue', 'default', 'do', 'else', 'false', 'finally', 'for', 'function', 'if', 'in',
  'new', 'null', 'return', 'switch', 'this', 'throw', 'true', 'try', 'typeof', 'var', 'while',
];

module.exports = { SERVER, SERVER_OBJECTS, AT_FUNCTIONS, BROWSER, BROWSER_OBJECTS, NAMED, KEYWORDS };
