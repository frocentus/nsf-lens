//! The names of Notes as people write them.
//!
//! LotusScript does not distinguish capital letters, and the tables of the compiler
//! have all names in upper case. Only suggestions need the usual spelling.

use std::collections::HashMap;
use std::sync::OnceLock;

/// The classes of Notes, their members and events.
const NAMES: &str = "\
Abbreviated Abstract Accept AcceptCounter ACL ACLActivityLog ACLImportOption ActionHandler \
Activate Add \
AddBookmark AddCertifierToAddressBook AddCollection AddColumn AddDatabase AddDatabaseToPortfolio \
AddDefaultAlarm \
AddDocument AddDominoQuery AddEntry AddFormula AddGroupMembers AddInstance \
AddInternetCertificateToUser AddInvitees AddLinkByIDs AddNewLine AddPageBreak AddParameter \
AddParticipant Addr821 Addr822Comment1 Addr822Comment2 Addr822Comment3 Addr822LocalPart \
Addr822Phrase AddressBooks AddRole AddRow AddServerToAddressBook AddServerToCluster AddTab \
AddUserProfile AddUserToAddressBook AddValText AddXMLDeclNode AdjustDay AdjustHour AdjustMinute \
AdjustMonth AdjustSecond AdjustYear ADMD AdministrationServer Agents Alarm Alias Aliases \
Alignment AllDocuments AllEntries AlternateColor AlternateName AltOrgUnit AltOrgUnitLang \
AMString AppendArray AppendChild AppendData AppendDocLink AppendElement AppendItemValue \
AppendObject AppendParagraphStyle AppendRTFile AppendRTItem AppendStyle AppendTable AppendText \
AppendToTextList ApplyRepeatChanges ApproveDeletePersonInDirectory ApproveDeleteServerInDirectory \
ApproveDesignElementDeletion ApproveHostedOrgStorageDeletion ApproveMailFileDeletion \
ApproveMovedReplicaDeletion ApproveNameChangeRetraction ApproveRenamePersonInDirectory \
ApproveRenameServerInDirectory ApproveReplicaDeletion ApproveResourceDeletion \
ArchiveDestinations ArchiveNow ArchiveNowByPolicy AttachmentOmittedText AttachVCard \
AttributeName Attributes AttributeValue Authors AutoReload AutoSendNotices AutoUpdate \
AvailableItems AvailableNames AvailableView BackgroundColor BarColor BeginInsert BeginSection \
Blue Bold BoundaryEnd BoundaryStart BufferMaxEntries BuildCollection Button Bytes CacheSize \
CalendarDateTime CalendarDateTimeEnd CalendarInstance CalendarProfile Cancel CanCreateDocuments \
CanCreateLSOrJavaAgent \
CanCreatePersonalAgent CanCreatePersonalFolder CanCreateSharedFolder CanDeleteDocuments \
Canonical CanReplicateOrCopyDocuments CaretCategory CaretNoteID Categories Categorize \
CertificateAuthorityOrg CertificateExpiration CertifierFile CertifierIDFile CertifierName \
CertifierPassword ChangeHTTPPassword Charset CheckAlarms CheckDoubleBook ChildCount Class \
ClassName Clear \
ClearAllTabs ClearCollection ClearHistory ClearJavaError ClearProperty Click Clone Close \
CloseMIMEEntities CollapseAllSections Color ColorLegend Column ColumnCount ColumnIndentLevel \
Columns ColumnValues Comment Common CommonOwner CommonUserName Compact CompactWithOptions \
CompileLotusScript Completion ComposeDocument ComputeWithForm ConfigureMailAgent ConfirmNotice \
Contains \
Content ContentAsText ContentSubType ContentType Context ConvertMime ConvertNotesbitmapsToGIF \
ConvertToMIME ConvertToZone ConvertToZoneCanonical Copy CopyAllItems CopyColumn CopyItem \
CopyItemToDocument CopyToDatabase Count Counter Country Create CreateACLEntry \
CreateAdministrationProcess CreateAdministrationProcessNotConnected CreateAndCopy \
CreateArchiveSettings CreateAttributeNode CreateCDATASectionNode CreateChildEntity \
CreateColorObject CreateColumn CreateCommentNode CreateCopy Created CreateDateRange \
CreateDateTime CreateDocument CreateDocumentCollection CreateDocumentFragmentNode \
CreateDocumentNode CreateDominoQuery CreateDOMParser CreateDXLExporter CreateDXLImporter \
CreateElementNode CreateEntityReferenceNode CreateEntry CreateEntryFrom CreateFromTemplate \
CreateFTIndex CreateHeader CreateHTTPRequest CreateIndex CreateJSONNavigator CreateLLMRequest \
CreateLog CreateMailDb CreateMIMEEntity CreateName CreateNavigator CreateNewsgroup \
CreateNewsletter CreateNotationNode CreateNoteCollection CreateObject CreateOutline \
CreateParentEntity CreateProcessingInstructionNode CreateQueryResultsProcessor CreateRange \
CreateRepeatHierarchy CreateReplica CreateReplyMessage CreateRichTextItem \
CreateRichTextParagraphStyle CreateRichTextStyle CreateSAXParser CreateStream CreateTextNode \
CreateTimer CreateView CreateViewFromTemplate CreateViewNav CreateViewNavFrom \
CreateViewNavFromCategory CreateViewNavFromChildren CreateViewNavFromDescendants \
CreateViewNavFromKey CreateXMLDeclNode CreateXMLReformatter CreateXSLTransformer \
Create_DialEntry_Dialog CreateMemo CreateRepeatExceptions CrossCertify CurrencyDigits \
CurrencySymbol Current CurrentAccessLevel \
CurrentAgent CurrentCalendarDateTime CurrentDatabase CurrentDocument CurrentEndDate CurrentField \
CurrentItem \
CurrentMatch CurrentMatches CurrentName CurrentStartDate CurrentType CurrentView Cut CutoffDate \
CutoffDelete CutoffInterval \
Data Database DateFmt DateOnly DateSep DateTimeValue DBReplicaID DecimalSep Decline \
DeclineCounter DecodeContent DecommitEvent Decrypt DelayUpdates Delegate DelegateMailFile Delegee \
DeleteData \
DeleteDocument DeleteEntry DeleteGroup DeleteIDOnServer DeleteReplicas DeleteResource DeleteRole \
DeleteServer DeleteSignature DeleteUser DescendantCount Description DeselectAll \
DesignImportOption DesignTemplateName Destination DialogBox DialogBoxCanceled Disabled \
DisableRole DisplayAlternateNames DisplayComment DisplayHoursPerDay DisplayMeetingSuggestions \
DisplayParticipantStatus DisplayPeople DisplayResources DisplayRooms DisplayTwisties \
DoctypeSYSTEM Document DocumentContext DocumentElement DocumentImportOption Documents DocUNID \
DoNamespaces DontSendLocalSecurityUpdates DoScore DoSubject DoVerb EditArchiveSettings \
EditDocument EditMode EditProfile EffectiveUserName Effects EmbeddedObjects EmbedObject \
EnableAlarm \
EnableAlarms Enabled EnableDbOptions EnableFolder EnableRole EncodeContent Encoding Encrypt \
EncryptionKeys EncryptionStrength EncryptOnSend EndDateTime EndInsert EndItemName EndSection \
EnforceUniqueShortName Entering EntriesProcessed EntryClass EntryCount EntryOptions ErrorMsg \
Execute ExecuteToJSON ExecuteToView Exiting ExitOnFirstFatalError ExpandAllSections Expiration \
Explain Export ExtractFile Field FieldAppendText FieldClear FieldContains FieldGetText FieldHelp \
Fields FieldSetText FileCreated FileFormat FileModified FileName FilePath FileSize \
FindAndReplace FindFirstElement FindFirstMatch FindFirstName FindFirstString FindFreeTimeDialog \
FindFreeTimeDialogEx FindGroupInDomain FindLastElement FindNextElement FindNextMatch \
FindNextName FindNextString FindNthElement FindNthMatch FindServerInDomain FindString \
FindUserInDomain FinishReason FirstChild FirstLineLeftMargin FitBelowFields FitToWindow Fixup \
Folder FolderReferences FolderReferencesEnabled FontColor FontFace FontPointSize FontSize \
FontStyle ForceNoteFormat FormatDocument FormatMsgWithDoclinks FormDBIDItem Forms Formula \
FormUsers Forward FrameText FreeLookupBuffer FreeTimeSearch FTDomainSearch FTIndexFrequency \
FTSearch FTSearchRange FTSearchScore GenerateMessageID GenerateRepeatDates GenerateRepeatDatesExt \
Generation Get \
GetAgent GetAllDocumentsByKey GetAllEntriesByKey GetAllReadDocuments GetAllReadEntries \
GetAllUnreadDocuments GetApptUnidFromUID GetArchivePath GetAsDocument GetAttachment GetAttribute \
GetAttributeNode GetAvailableCommands GetCalendar GetChild GetClass GetClassMethods \
GetClassProperties GetColumnValues GetContentAsBytes GetContentAsText GetCurrentDatabase \
GetDatabase GetDbDirectory GetDirectory GetDocument GetDocumentByID GetDocumentByKey \
GetDocumentByUNID GetDocumentByURL GetDOMIAuthHeader GetElement GetElementByName \
GetElementByPointer GetElementsByTagName GetEmbeddedObject GetEncryptionKeys GetEntityAsText \
GetEntries GetEntry GetEntryByID GetEntryByKey GetEntryByNoteID GetEntryByUNID \
GetEnvironmentString GetEnvironmentValue GetFields GetFieldType GetFirst GetFirstChildEntity \
GetFirstDatabase GetFirstDocument GetFirstElement GetFirstEntry GetFirstImportedNoteId \
GetFirstInstance GetFirstItem GetFirstItemValue GetFirstNoteId GetForm GetFormattedText \
GetHeaderVal GetHeaderValAndParams GetIDFromServer GetIDVault GetItem GetItemValue \
GetItemValueCustomDataBytes GetItemValueDateTimeArray GetLast GetLastDocument GetLastElement \
GetLastEntry GetLastJavaError GetLastNoteID GetListOfTunes GetMailInfo GetMethod GetMIMEEntity \
GetModifiedDocuments GetName GetNamedDocCollection GetNamedDocument GetNewInvitations \
GetNewsgroupPath GetNext GetNextCategory GetNextDatabase GetNextDocument GetNextElement \
GetNextEntity GetNextEntry GetNextImportedNoteId GetNextInstance GetNextItem GetNextItemValue \
GetNextNoteId GetNextSibling GetNoteIDs GetNotesFont GetNoticeByUNID GetNotices GetNth \
GetNthDocument GetNthElement GetNthEntry GetNthHeader GetNthItemValue GetObject GetOption \
GetOutline GetOutstandingInvitations GetParamVal GetParent GetParentDocument GetParentEntity \
GetParticipants GetPerformanceDocument GetPos GetPosition GetPrev GetPrevCategory \
GetPrevDocument GetPrevEntity GetPrevEntry GetPrevNoteID GetPrevSibling GetProfileDocCollection \
GetProfileDocument GetProfileDocumentWithRefresh GetProperty GetPropertyBroker GetPropertyValue \
GetRead GetReceivedItemText GetRecurrenceID GetResponseHeaders GetScheduleData \
GetSchedulerObject GetSelectedText GetSomeHeaders GetSuggestions GetType GetUnformattedText \
GetUNID GetURLHeaderInfo GetUserID GetUserIDFile GetUserInfo GetUserPolicySettings GetValue \
GetValueCustomDataBytes GetValueDateTimeArray GetView GetWin32Domain Get_DialEntry_Info \
Get_DialEntry_List GetCSItemsFromSelection GetMessageRepeatDates GetMostRecentEventNotices \
GetParticipantStatus GetRepeatDates GetRepeatRescheduleDates GetUnappliedNotices Given GMTTime \
GotoBottom GotoField GotoNextField GotoPrevField GotoTop \
GrantAccess Green GroupAuthorizationOnly GroupList HasChildNodes HasChildren HasEmbedded \
HashPassword HasItem HasProperty HasRunSinceModified HasValidInstance HeaderAlignment \
HeaderFontColor \
HeaderFontFace HeaderFontPointSize HeaderFontStyle HeaderLines HeaderName HeaderObjects Headers \
HiddenChars HideFormula HorzScrollBar HotSpotText HotSpotTextStyle HttpURL Hue \
ICalCompatibilityBackgroundCalculate ICalCompatibilityGetCompatUsers ICalCompatibilityMode \
ICalCompatibilityModeAuto ICalCompatibilityModeCalculate IDType \
IgnoreDeletes IgnoreDestDeletes ImagesText Import ImportedNoteCount ImportItem ImportSignature \
InAlarmFolder \
IndentLevel Init InitDateTimeItems Initials InPreviewPane InputPropertyContext \
InputValidationOption InsertData \
InsertText InstanceCollisionState InterLineSpacing International InternetLevel InternetName \
Intersect Interval \
InViewEdit InvitationHasAnyNotices Invoke IsAccentSensitiveSort IsActionInPast IsActivatable \
IsAdminNames IsAdminReaderAuthor \
IsAdminServer IsAuthors IsCalendar IsCaseSensitiveSort IsCategorized IsCategory \
IsCertificateAuthorityAvailable IsClusterReplication IsCommandAvailable IsConfigurationDirectory \
IsConflict IsCurrencySpace IsCurrencySuffix IsCurrencyZero IsCurrentAccessPublicReader \
IsCurrentAccessPublicWriter IsDateDMY IsDateMDY IsDateYMD IsDB2 IsDefault IsDefaultView \
IsDeleted IsDesignLockingEnabled IsDirectoryCatalog IsDocument IsDocumentLockingEnabled IsDST \
IsEmbeddedInsideWCT IsEnabled IsEncrypted IsEOS IsExpanded IsExtendedAccess IsField IsFolder \
IsFontBold IsFontItalic IsFontStrikethrough IsFontUnderline IsFormula IsFTIndexed IsGroup \
IsHeaderFontBold IsHeaderFontItalic IsHeaderFontStrikethrough IsHeaderFontUnderline IsHidden \
IsHiddenFromNotes IsHiddenFromWeb IsHideDetail IsHideFormula IsHierarchical IsIcon IsIDInVault \
IsIncludeACL IsIncludeAgents IsIncludeDocuments IsIncludeForms IsIncludeFormulas \
IsInMultiDbIndexing IsInput IsInService IsInThisDB IsLink IsModified IsMultiDbSearch IsNames \
IsNewDoc IsNewNote IsNorthAmerican IsNotesAgent IsNull IsNumberAttribParens \
IsNumberAttribPercent IsNumberAttribPunctuated IsOnServer IsOpen IsPendingDelete IsPerson \
IsPrivate IsPrivateAddressBook IsProfile IsProhibitDesignRefresh IsProtected IsPublic \
IsPublicAddressBook IsPublicReader IsPublicWriter IsReaders IsReadOnly IsResize \
IsResortAscending IsResortDescending IsResortToView IsResponse IsRoamingUser IsRoleEnabled \
IsSecondaryResort IsSecondaryResortDescending IsServer IsShowTwistie IsSigned IsSortDescending \
IsSorted IsSpecified IsSubForm IsSummary IsTime24Hour IsTotal IsUIDocOpen IsValid IsValidDate \
IsValidTime \
IsWebAgent IsWorkflowEnabled Italic ItemName Items JavaClass JavaError JavaMethod \
JavaMethodCollection JavaObject \
JavaProperty JavaPropertyCollection JavaSession JClass KeepSelectionFocus Key Keyword Label \
Language LastAccessed LastBuildTime LastChild LastExitStatus LastFixup LastFTIndexed \
LastModified LastRun LeftMargin Length Level LimitMatches LimitRevisions LimitUpdatedBy \
ListInDbCatalog ListIndexes ListSep LocalName LocalTime Lock LockHolders LockProvisional Log \
LogAction LogActions LogComment LogError LogErrors LogEvent LookupAllNames LookupNames LSGMTTime \
LSLocalTime Luminance MailACLManager MailAddress MailCreateFTIndex MailInternetAddress \
MailOwnerAccess MailQuotaSizeLimit MailQuotaWarningThreshold MailReplicaServers MailSystem \
MailTemplateName MakeResponse Managers MarkAllRead MarkAllUnread MarkForDelete MarkItemsModified \
MarkRead \
MarkTempItems MarkUnread MatchLocated MaxEntries MaxLevel MaxRedirects MaxScanDocs \
MaxScanEntries MaxSize Merge Message MethodName MIMEOption MinPasswordLength ModifiedSinceSaved \
Modifier ModifyInvitees MoveEntry MoveMailUser MoveReplica MoveRoamingUser \
MoveUserInHierarchyComplete MoveUserInHierarchyRequest Name NamedElement NameOfProfile NameSpace \
NamespaceURI NavBarSetPrevNextState NavBarSetText NavBarSpinnerStart NavBarSpinnerStop Navigator \
NeedsRescheduleWarning \
NextSibling NodeName NodeType NodeValue NoIDFile NoteID NotesACL NotesACLEntry \
NotesAdministrationProcess NotesAgent NotesBuildVersion NotesCalendar NotesCalendarEntry \
NotesCalendarNotice NotesColor NotesColorObject NotesCSCalendarProfile NotesCSEventDocument \
NotesCSEventOwnerDocument NotesCSEventParticipantDocument NotesCSParticipantInstance \
NotesCSParticipantTable \
NotesCSRequestInstance NotesCSReservationDocument NotesCSUpdateInstance NotesDatabase \
NotesDateRange NotesDateTime \
NotesDbDirectory NotesDirectory NotesDirectoryNavigator NotesDocument NotesDocumentCollection \
NotesDOMAttributeNode NotesDOMCDATASectionNode NotesDOMCharacterDataNode NotesDOMCommentNode \
NotesDOMDocumentFragmentNode NotesDOMDocumentNode NotesDOMDocumentTypeNode NotesDOMElementNode \
NotesDOMEntityNode NotesDOMEntityReferenceNode NotesDominoQuery NotesDOMNamedNodeMap \
NotesDOMNode NotesDOMNodeList NotesDOMNotationNode NotesDOMParser \
NotesDOMProcessingInstructionNode NotesDOMTextNode NotesDOMXMLDeclNode NotesDXLExporter \
NotesDXLImporter NotesEmbeddedObject NotesFont NotesForm NotesHTTPRequest NotesIDVault \
NotesInternational NotesItem NotesJSONArray NotesJSONElement NotesJSONNavigator NotesJSONObject \
NotesLLMRequest NotesLLMResponse NotesLog NotesMIMEEntity NotesMIMEHeader NotesName \
NotesNewsletter NotesNoteCollection NotesOutline NotesOutlineEntry NotesProperty \
NotesPropertyBroker NotesQueryResultsProcessor NotesRegistration NotesReplication \
NotesReplicationEntry NotesRichTextDocLink NotesRichTextItem NotesRichTextNavigator \
NotesRichTextParagraphStyle NotesRichTextRange NotesRichTextSection NotesRichTextStyle \
NotesRichTextTab NotesRichTextTable NotesSAXAttributeList NotesSAXException NotesSAXParser \
NotesSession NotesStream NotesTimer NotesUIDatabase NotesUIDocument NotesUIScheduler NotesUIView \
NotesUIWorkspace NotesURL NotesUserID NotesVersion NotesView NotesViewColumn NotesViewEntry \
NotesViewEntryCollection NotesViewNavigator NotesWin32Domain NotesXMLProcessor \
NotesXMLReformatter NotesXSLTransformer NoticeAppliedState NoticeDocument NoticeType NoViews \
NumActions NumberAttrib NumberDigits \
NumberFormat NumberOfChildNodes NumberOfEntries NumErrors Object ObjectExecute \
OLEObjectOmittedText OmitItemNames OmitMiscFileObjects OmitOLEObjects OmitRichtextAttachments \
OmitRichtextPictures OnBehalfOf OnBlur OnChange OnFocus OnHelp OnIntervalChange OnLoad OnSelect \
OnSize OnSubmit OnSuggestionsAvailable OnUnload Open OpenAgentLog OpenByReplicaID OpenDatabase \
OpenFileDialog OpenFileLog OpenFrameSet OpenIfModified OpenMail OpenMailLog OpenNavigator \
OpenNotesLog OpenPage OpenURLDb OpenView OpenWithFailover Organization OrgDirectoryPath OrgUnit \
OrgUnit1 OrgUnit2 OrgUnit3 OrgUnit4 OriginalEndDate OriginalStartDate OriginalType OutlineReload \
Output OutputDOCTYPE OverwriteCheckEnabled \
OverwriteFile Owner Pagination ParameterDocID Parent ParentDatabase ParentDocumentUNID \
ParentEvent \
ParentNode ParentView ParentViewName Parse PartialText ParticipantTable ParticipantTableCopy \
PassThruHTML Paste \
Patch PercentUsed PhraseName PickListCollection PickListStrings PictureOmittedText Platform \
PlayTune PMString PolicyName Position Post PostDocumentDelete PostDragDrop PostDropToArchive \
PostEntryResize PostModeChange PostOpen PostPaste PostRecalc PostSave PostSend Preamble \
PreferJSONNavigator PreferStrings PreferUTF8 Prefix PrepareToSave PreviewDocLink PreviewParentDoc \
PreviousSibling Print Priority PRMD Process ProgramName ProhibitDesignUpdate Prompt PropertyName \
ProtectReaders ProtectUsers PublicID PublicKeySize Publish Put PutAllInFolder PutInAlarmsFolder \
PutInFolder \
PutInFolderByUNID PutUserIDFile Query QueryAccess QueryAccessPrivileges QueryAccessRoles \
QueryAddToFolder QueryClose QueryDocumentDelete QueryDocumentUndelete QueryDragDrop \
QueryDropToArchive QueryEntryResize QueryModeChange QueryOpen QueryOpenDocument QueryPaste \
QueryRecalc QuerySave QuerySend Read Readers ReadRange ReadText ReadXLotusPropsOutputLevel \
RebuildDesignCatalog Recertify RecertifyServer RecertifyUser Red Refresh RefreshDesignCatalog \
RefreshFullText RefreshHideFormulas RefreshParentNote RefreshViews RegionDoubleClick \
RegisterNewCertifier RegisterNewServer RegisterNewUser RegisterNewUserWithPolicy RegistrationLog \
RegistrationServer Reload ReloadWindow Remove RemoveAlarm RemoveAll RemoveAllFromFolder \
RemoveAttribute \
RemoveAttributeNode RemoveCancelled RemoveChild RemoveColumn RemoveEntry RemoveFromFolder \
RemoveFromFolderByUNID RemoveFTIndex RemoveIndex RemoveInvitees RemoveItem RemoveLinkage \
RemoveParticipants RemovePermanently RemoveRow RemoveServerFromCluster RenameGroup \
RenameNotesUser RenameRole RenameWebUser RenderToRTItem RepairEvent RepeatInstanceEvent \
RepeatModify ReplaceChild ReplaceData \
ReplaceDBProperties ReplaceItemValue ReplaceItemValueCustomDataBytes ReplicaID \
ReplicaRequiredForReplaceOrUpdate Replicate ReplicationInfo ReplyDomain ReplyTo RequestInfo \
Reset ResetHeaders ResetNamedVariables ResetProxy ResetUserPassword Resolve ResortToViewName \
ResortView ResponseCode Responses RestrictToItemNames RetrievePOP3Mail RevokeAccess \
RichTextOption RightMargin RightToLeft RoamingCleanupPeriod RoamingCleanupSetting RoamingServer \
RoamingSubdir Role RoleName Roles Row RowCount RowLabels RowLines Ruler Run RunOnServer \
RunReadOnly RunWithDocumentContext Saturation Save SavedData SaveFileDialog SaveMessageOnSend \
SaveNewVersion SaveToDisk SAX_Characters SAX_EndDocument SAX_EndElement SAX_Error SAX_FatalError \
SAX_IgnorableWhitespace SAX_NotationDecl SAX_ProcessingInstruction SAX_StartDocument \
SAX_StartElement SAX_UnparsedEntityDecl SAX_Warning ScheduleGridStart SchedulerName Search \
SearchAllDirectories SecondaryResortColumnIndex SelectACL SelectActions SelectAgents SelectAll \
SelectAllAdminNotes SelectAllCodeElements SelectAllDataNotes SelectAllDesignElements \
SelectAllFormatElements SelectAllIndexElements SelectAllNotes SelectDatabaseScript \
SelectDataConnections SelectDocument SelectDocuments SelectFolders SelectForms SelectFramesets \
SelectHelpAbout SelectHelpIndex SelectHelpUsing SelectIcon SelectImageResources SelectionFormula \
SelectJavaResources SelectMiscCodeElements SelectMiscFormatElements SelectMiscIndexElements \
SelectNavigators SelectOutlines SelectPages SelectProfiles SelectReplicationFormulas \
SelectScriptLibraries SelectSharedFields SelectStyleSheetResources SelectSubforms SelectViews \
Send SendConsoleCommand SendUpdatedInfo SentByAgent SequenceNum Serialize Server ServerHint \
ServerName SetAction SetAliases SetAlternateColor SetAnyDate SetAnyTime SetAttribute \
SetAttributeNode SetAttributeNS SetBarColor SetBegin SetCalendarDateTime SetCharOffset SetColor \
SetContentFromBytes \
SetContentFromText SetCurrentLocation SetDefaultAlarm SetDueState SetEnableOutlookSupport SetEnd \
SetEnvironmentVar \
SetHeaderField SetHeaderVal SetHeaderValAndParams SetHotSpotTextStyle SetHSL SetInput \
SetNamedElement SetNamedVariable SetNoteLink SetNow SetOption SetOutput SetParamVal \
SetParticipantsFromItems SetParticipantsFromTable SetPosition SetPositionAtEnd SetPropertyValue \
SetProxy SetProxyUser SetRGB SetServerDirectoryAssistanceSettings SetStyle SetStylesheet \
SetSuggestionRange SetTab SetTabs SetTargetFrame SetTitleStyle SetURL SetUserPasswordSettings \
SetValue SetValueCustomDataBytes SetViewIcon ShortName SiblingCount Sign Signature \
SignDatabaseWithServerID Signer SignOnSend SinceTime Size SizeQuota SizeWarning Source Spacing \
SpacingAbove SpacingBelow SpellCheck SplitText StackTrace StampAll StampAllMulti Standalone \
StartDateTime StartItemName Status StatusName StoreIDInAddressBook StoreIDInMailfile \
StrikeThrough Stringify \
Style SubjectItemName SubstringData Subtract Surname SwitchToID SynchInternetPassword \
SyncUserIDFile SystemID Tabs TagName Target TemplateName TentativelyAccept Text TextParagraph \
TextRun ThousandsSep TimeDateFmt TimeDifference TimeDifferenceDouble TimeFmt TimeOnly TimeoutSec \
TimeSep TimeZone TimeZoneFmt Title TitleStyle Today Tomorrow TopLevelEntryCount TransactionBegin \
TransactionCommit TransactionRollback Trigger Truncate TrustedOnly Type TypeItemName TypeName UID \
UncompressAttachments UndeleteExpireTime Underline UNID UniformAccess UniversalID \
UnknownTokenLogOption Unlock UnprocessedDocuments UnprocessedFTSearch UnprocessedFTSearchRange \
UnprocessedSearch UntilTime Update UpdateAddressBook UpdateAll UpdateBusytimeInfo \
UpdateDateTimeItems UpdateDateTimeItemsWithZone UpdateFTIndex UpdateNotice \
UpdateParticipantsFromItems UpdateParticipantsFromTable UpdateParticipantStatus \
UpdateProcessedDoc UpgradeUserToHierarchical URL URLDatabase URLOpen UseCertificateAuthority \
UseContextServer UseHideFormula UseLSX UserGroupNameList UserName UserNameList UserType \
ValidateEvent \
ValidationStyle Value ValueLength Values Verbs Verifier VerifyPassword Version View ViewAlias \
ViewInheritedFrom ViewInheritedName ViewName ViewRebuild ViewRebuildByDBID ViewRefresh \
ViewRefreshByDBID Views ViewUNID WasMailed Width WindowHandle WindowTitle Write WriteText \
Yesterday \
ZoneTime";

/// The functions of the language with their arguments. Two forms have a `|`
/// between them.
pub const FUNCTIONS: &[&str] = &[
    "Abs(number)",
    "ACos(number)",
    "ArrayAppend(array, other)",
    "ArrayGetIndex(array, value [, compare])",
    "ArrayReplace(array, find, replacement)",
    "ArrayUnique(array [, compare])",
    "Asc(text)",
    "ASin(number)",
    "ATn(number)",
    "ATn2(x, y)",
    "Bin(number)",
    "CBool(value)",
    "CByte(value)",
    "CCur(value)",
    "CDat(value)",
    "CDbl(value)",
    "Chr(code)",
    "CInt(value)",
    "CLng(value)",
    "CodeLock(lock)",
    "CodeLockCheck(lock)",
    "CodeUnlock(lock)",
    "Command()",
    "Cos(angle)",
    "CSng(value)",
    "CStr(value)",
    "CurDir([drive])",
    "CurDrive()",
    "CVar(value)",
    "CVDate(value)",
    "DataType(value)",
    "Date()",
    "DateNumber(year, month, day)",
    "DateSerial(year, month, day)",
    "DateValue(text)",
    "Day(date)",
    "Dir([path [, attributes]])",
    "DoEvents()",
    "Environ(name)",
    "EOF(file)",
    "Err()",
    "Error([number])",
    "Erl()",
    "Evaluate(formula [, document])",
    "Execute(script)",
    "Exp(number)",
    "FileAttr(file, kind)",
    "FileDateTime(path)",
    "FileLen(path)",
    "Fix(number)",
    "Format(value [, format])",
    "Fraction(number)",
    "FreeFile()",
    "FullTrim(value)",
    "GetAttr(path)",
    "GetFileAttr(path)",
    "GetObject([path [, class]])",
    "GetThreadInfo(kind)",
    "Hex(number)",
    "Hour(time)",
    "IMESetMode(mode)",
    "IMEStatus()",
    "Implode(array [, separator])",
    "Input(count, #file)",
    "InputB(count, #file)",
    "InputBox(prompt [, title [, default [, x, y]]])",
    "InputBP(count, #file)",
    "InStr(text, find)|InStr(start, text, find [, compare])",
    "InStrB(text, find)|InStrB(start, text, find)",
    "InStrBP(text, find)|InStrBP(start, text, find)",
    "InStrC(text, find)|InStrC(start, text, find [, compare])",
    "Int(number)",
    "IsArray(value)",
    "IsDate(value)",
    "IsDefined(name)",
    "IsElement(element)",
    "IsEmpty(value)",
    "IsList(value)",
    "IsNull(value)",
    "IsNumeric(value)",
    "IsObject(value)",
    "IsScalar(value)",
    "IsUnknown(value)",
    "Join(array [, separator])",
    "LBound(array [, dimension])",
    "LCase(text)",
    "Left(text, count)",
    "LeftB(text, count)",
    "LeftBP(text, count)",
    "LeftC(text, count)",
    "Len(value)",
    "LenB(value)",
    "LenBP(text)",
    "LenC(text)",
    "ListTag(element)",
    "Loc(file)",
    "LOF(file)",
    "Log(number)",
    "LTrim(text)",
    "MessageBox(text [, buttons [, title]])",
    "Mid(text, start [, count])",
    "MidB(text, start [, count])",
    "MidBP(text, start [, count])",
    "MidC(text, start [, count])",
    "Minute(time)",
    "Month(date)",
    "MsgBox(text [, buttons [, title]])",
    "Now()",
    "Oct(number)",
    "Replace(value, find, replacement [, start [, count [, compare]]])",
    "Right(text, count)",
    "RightB(text, count)",
    "RightBP(text, count)",
    "RightC(text, count)",
    "Rnd([number])",
    "Round(number, places)",
    "RTrim(text)",
    "Second(time)",
    "Seek(file)",
    "Sgn(number)",
    "Shell(program [, window])",
    "ShellID(program [, window])",
    "Sin(angle)",
    "Sleep(seconds)",
    "Space(count)",
    "Split(text [, separator [, count [, compare]]])",
    "Sqr(number)",
    "Str(number)",
    "StrComp(text, other [, compare])",
    "StrCompare(text, other [, compare])",
    "StrConv(text, conversion)",
    "String(count, character)",
    "StrLeft(text, find [, compare [, occurrence]])",
    "StrLeftBack(text, find [, compare [, occurrence]])",
    "StrRight(text, find [, compare [, occurrence]])",
    "StrRightBack(text, find [, compare [, occurrence]])",
    "StrToken(text, separator, number [, compare])",
    "Tan(angle)",
    "Time()",
    "TimeNumber(hour, minute, second)",
    "Timer()",
    "TimeSerial(hour, minute, second)",
    "TimeValue(text)",
    "Today()",
    "Trim(text)",
    "TypeName(value)",
    "UBound(array [, dimension])",
    "UCase(text)",
    "UChr(code)",
    "UString(count, character)",
    "Uni(text)",
    "Val(text)",
    "VarType(value)",
    "Weekday(date)",
    "Year(date)",
    "Yield()",
    "CreateObject(class)",
    "LSI_Info(kind)",
    "CreateLock(name)",
    "DestroyLock(lock)",
    "Bind([class] object)",
];

/// The usual spelling of a class or member, by its name in upper case.
pub fn proper(name: &str) -> Option<&'static str> {
    static KNOWN: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let names = NAMES.split_ascii_whitespace();
        names.map(|name| (name.to_uppercase(), name)).collect()
    });
    known.get(name).copied()
}

/// The forms of a function with their arguments, by its name in upper case.
pub fn function(name: &str) -> Option<impl Iterator<Item = &'static str>> {
    let is_it = |form: &&&str| {
        form.split('(')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    };
    FUNCTIONS.iter().find(is_it).map(|forms| forms.split('|'))
}

#[cfg(test)]
mod tests {
    use super::super::words;
    use super::*;
    use crate::script_compiler::classes::{self, events};

    #[test]
    fn every_name_has_a_spelling() {
        for class in classes::all() {
            assert!(proper(class.name).is_some(), "{}", class.name);
            for member in class.members {
                assert!(proper(member.name).is_some(), "{}", member.name);
            }
        }
        for event in events::all() {
            assert!(proper(event.name).is_some(), "{}", event.name);
        }
    }

    #[test]
    fn every_function_has_its_arguments() {
        for (name, counts) in words::functions() {
            let forms: Vec<_> = function(name).expect(name).collect();
            let form = |form: &str| {
                let inside = form.split_once('(').unwrap().1.strip_suffix(')').unwrap();
                let most = match inside.is_empty() {
                    true => 0,
                    false => inside.matches(',').count() + 1,
                };
                let needed = inside.split('[').next().unwrap();
                let least = needed.split(',').filter(|p| !p.trim().is_empty()).count();
                (least, most)
            };
            let forms: Vec<_> = forms.into_iter().map(form).collect();
            if name == "BIND" {
                continue;
            }
            let digits: Vec<_> = counts.bytes().map(|b| usize::from(b - b'0')).collect();
            assert_eq!(forms[0].0, digits[0], "{name}");
            // What the numbers above three are for is not known.
            let most = forms.iter().map(|f| f.1).max().unwrap();
            let is_box = matches!(name, "MSGBOX" | "MESSAGEBOX" | "INPUTBOX");
            assert!(is_box || most == *digits.last().unwrap(), "{name}");
        }
        assert_eq!(FUNCTIONS.len(), words::functions().count());
    }
}
