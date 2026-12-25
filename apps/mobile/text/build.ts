/**
 * Writes the app's wording: `strings.contract` (its shape) and `km.json` and
 * `en.json`. Run it with `bun text/build.ts` after changing this file or the
 * desktop's wording; `--check` only says whether the files are up to date.
 *
 * What both apps say comes from the desktop (apps/desktop/src/i18n), so it is
 * reviewed once. Only what a phone or tablet needs is written here, in both
 * languages. `REVIEW` marks Khmer that a native speaker hasn't checked yet.
 *
 * Contract has no functions in data, so "Connecting to ${who}…" becomes
 * "Connecting to {who}…" and app.contract fills it in.
 */
import { en } from "../../desktop/src/i18n/en";
import { km } from "../../desktop/src/i18n/km";
import type { Strings } from "../../desktop/src/i18n/en";
import app from "../app.json";

type Code = { code: string; text: string };
type Table = Record<string, string | Code[]>;

/** A desktop message with its arguments left open: `open(f, "who")` → "… {who} …". */
const open = (message: (...args: never[]) => string, ...names: string[]) =>
  (message as (...args: string[]) => string)(...names.map((name) => `{${name}}`));

const codes = (table: Record<string, string>): Code[] =>
  Object.entries(table).map(([code, text]) => ({ code, text }));

const shared = (s: Strings): Table => ({
  settings: s.app.settings,
  online: s.network.online,
  connecting: s.network.connecting,
  offline: s.network.offline,

  cancel: s.common.cancel,
  close: s.common.close,
  save: s.common.save,
  saved: s.common.saved,
  remove: s.common.remove,
  edit: s.common.edit,
  connect: s.common.connect,
  showPassword: s.common.showPassword,
  hidePassword: s.common.hidePassword,

  justNow: s.common.justNow,
  minutesAgo: open(s.time.minutesAgo, "n"),
  hoursAgo: open(s.time.hoursAgo, "n"),
  yesterday: s.time.yesterday,
  daysAgo: open(s.time.daysAgo, "n"),
  never: s.contacts.never,

  connectTitle: s.home.helpSomeone,
  connectHint: s.home.remoteDeviceHint,
  addressInvalid: s.home.addressInvalid,
  usePassword: s.home.addPassword,
  devices: s.home.yourDevices,
  devicesEmptyTitle: s.home.recentEmptyTitle,
  devicesEmpty: s.home.recentEmpty,
  offlineTitle: s.notices.offlineTitle,
  offlineBody: s.notices.offlineBody,
  retry: s.notices.retry,

  address: s.contacts.address,
  addDevice: s.contacts.addTitle,
  editDevice: s.contacts.editTitle,
  name: s.contacts.alias,
  namePlaceholder: s.contacts.aliasPlaceholder,
  favourite: s.contacts.favourite,
  markFavourite: s.contacts.markFavourite,
  deviceActions: open(s.contacts.actions, "name"),
  removeTitle: s.contacts.deleteConfirmTitle,
  addToAddressBook: s.recent.addToAddressBook,

  connectingTitle: s.session.connectingTitle,
  connectingTo: open(s.session.connectingTo, "who"),
  awaitingTitle: s.session.awaitingTitle,
  awaitingBody: open(s.session.awaitingBody, "who"),
  authenticatingTitle: s.session.authenticatingTitle,
  authenticatingBody: s.session.authenticatingBody,
  failedTitle: s.session.failedTitle,
  closedTitle: s.session.closedTitle,
  reconnect: s.session.reconnect,
  waitingForVideo: s.session.waitingForVideo,
  remoteScreen: open(s.session.remoteScreen, "who"),
  viewOnly: s.session.viewOnly,
  viewOnlyHint: s.session.viewOnlyHint,
  encrypted: s.session.encrypted,
  peerKeyTitle: s.session.fingerprintTitle,
  peerKeyHint: s.session.fingerprintHint,
  passwordTitle: s.session.passwordTitle,
  passwordBody: open(s.session.passwordBody, "who"),
  password: s.session.passwordLabel,
  unlock: s.session.passwordSubmit,
  wrongPasswordLeft: open(s.wrongPasswordLeft as never, "n"),

  identityTitle: s.identity.title,
  trust: s.identity.trust,
  trustTitle: s.identity.confirmTitle,
  trustBody: open(s.identity.confirmBody, "who"),
  trustConfirm: s.identity.confirm,

  controls: s.toolbar.label,
  keyboard: s.toolbar.keyboard,
  screen: s.toolbar.screen,
  end: s.toolbar.end,
  endSession: s.toolbar.endSession,
  display: s.toolbar.display,
  primary: s.toolbar.displayPrimary,
  quality: s.toolbar.quality,
  speed: s.toolbar.qualitySpeed,
  speedHint: s.toolbar.qualitySpeedHint,
  balanced: s.toolbar.qualityBalanced,
  balancedHint: s.toolbar.qualityBalancedHint,
  best: s.toolbar.qualityBest,
  bestHint: s.toolbar.qualityBestHint,
  clipboard: s.keys.sectionClipboard,
  clipboardSync: s.toolbar.clipboard,
  clipboardDenied: s.toolbar.clipboardDenied,

  keys: s.toolbar.keys,
  securityScreen: s.keys.ctrlAltDel,
  taskManager: s.keys.ctrlShiftEsc,
  switchApps: s.keys.altTab,
  closeWindow: s.keys.altF4,
  lockScreen: s.keys.winL,
  superKey: s.keys.super,
  spotlight: s.keys.cmdSpace,
  printScreen: s.keys.printScreen,
  sendClipboard: s.keys.sendClipboard,
  sendClipboardHint: s.keys.sendClipboardHint,
  clipboardSent: s.keys.clipboardSent,

  chat: s.chat.title,
  chatEmpty: s.chat.empty,
  chatPlaceholder: s.chat.placeholder,
  send: s.chat.send,
  you: s.chat.you,

  files: s.files.title,
  sendFiles: s.files.send,
  filesEmptyTitle: s.files.emptyTitle,
  filesEmpty: s.files.emptyBody,
  filesDeniedTitle: open(s.files.notAllowedTitle, "who"),
  filesDenied: s.files.notAllowedBody,
  sent: s.files.sent,
  received: s.files.received,
  waiting: s.files.waiting,
  sending: s.files.sendingNow,
  receiving: s.files.receivingNow,
  cancelFile: open(s.files.cancelLabel, "name"),

  general: s.settings.general,
  network: s.settings.network,
  about: s.settings.about,
  language: s.settings.language,
  deviceName: s.settings.deviceName,
  server: s.settings.server,
  serverHint: s.settings.serverHint,
  serverApplied: s.settings.serverApplied,
  status: s.settings.serverStatus,
  defaultQuality: s.settings.defaultQuality,
  version: s.settings.version,
  fingerprint: s.settings.fingerprint,
  fingerprintHint: s.settings.fingerprintHint,
  tagline: s.settings.tagline,

  /** Why a session waits, failed or ended (`session.reason`). */
  reasons: codes(s.reasons),
  sendReasons: codes(s.transferReasons.send),
  receiveReasons: codes(s.transferReasons.receive),
});

/** Why a command was refused: the codes of `App::call` in crates/kr-mobile/src/app.rs. */
const refusals = (s: Strings, own: Record<string, string>): Code[] =>
  codes({
    invalid_address: s.home.addressInvalid,
    offline: s.reasons.server_unreachable,
    self_connect: s.reasons.self_connect,
    no_session: s.session.closedTitle,
    not_now: s.files.dropNotConnected,
    not_saved: s.errors.failed.save,
    invalid_server: s.settings.serverInvalid,
    clipboard_empty: s.keys.clipboardEmpty,
    ...own,
    other: s.errors.generic,
  });

const table = (s: Strings, own: Table, ownRefusals: Record<string, string>): Table => ({
  ...shared(s),
  // The same address as in the stores. Settings hides the link while it is unset.
  privacyUrl: (app as { privacy_policy?: string }).privacy_policy ?? "",
  ...own,
  refusals: refusals(s, ownRefusals),
});

const tables = {
  km: table(
    km,
    {
      thisDevice: "ឧបករណ៍នេះ", // REVIEW: new (mobile)
      thisDeviceHint: "បង្ហាញដល់អ្នកដែលអ្នកភ្ជាប់ទៅ។", // REVIEW: new (mobile)
      privacyPolicy: "គោលការណ៍ឯកជនភាព", // REVIEW: new (mobile)
      viewerOnly: "កម្មវិធីនេះសម្រាប់បញ្ជាកុំព្យូទ័រផ្សេង។ គ្មាននរណាអាចបញ្ជាទូរសព្ទ ឬថេប្លេតនេះពីចម្ងាយបានទេ។", // REVIEW: new (mobile)
      touchMode: "វិធីប៉ះ", // REVIEW: new (mobile)
      direct: "ប៉ះផ្ទាល់", // REVIEW: new (mobile)
      directHint: "ចុចត្រង់កន្លែងដែលអ្នកប៉ះ", // REVIEW: new (mobile)
      trackpad: "ផ្ទាំងប៉ះ", // REVIEW: new (mobile)
      trackpadHint: "អូសម្រាមដៃដើម្បីរំកិលទស្សន៍ទ្រនិច ដូចកុំព្យូទ័រយួរដៃ", // REVIEW: new (mobile)
      gestures: "ប៉ះម្ដងដើម្បីចុច។ ចុចឱ្យជាប់ដើម្បីចុចស្ដាំ។ ចុចឱ្យជាប់រួចអូស ដើម្បីរំកិលអ្វីមួយ។ អូសម្រាមដៃពីរដើម្បីរមូរ។ ច្បិចដើម្បីពង្រីក។", // REVIEW: new (mobile)
      addressZero: "លេខសម្គាល់មិនចាប់ផ្ដើមដោយលេខ 0 ទេ។", // REVIEW: new (mobile)
      padHint: "អូសដើម្បីរំកិលទស្សន៍ទ្រនិច។ ប៉ះដើម្បីចុច។ អូសម្រាមដៃពីរដើម្បីរមូរ។", // REVIEW: new (mobile)
      wholeScreen: "បង្ហាញអេក្រង់ទាំងមូល", // REVIEW: new (mobile)
      more: "ច្រើនទៀត", // REVIEW: new (mobile)
      hideControls: "លាក់ប៊ូតុង", // REVIEW: new (mobile)
      showControls: "បង្ហាញប៊ូតុង", // REVIEW: new (mobile)
      endTitle: "បញ្ចប់វគ្គនេះឬ?", // REVIEW: new (mobile)
      endBody: "ឯកសារដែលមិនទាន់រក្សាទុក នឹងត្រូវបាត់។", // REVIEW: new (mobile)
      stay: "បន្តវគ្គ", // REVIEW: new (mobile)
      saveFile: "រក្សាទុកឯកសារ…", // REVIEW: new (mobile)
      fileSaved: "បានរក្សាទុកឯកសារ", // REVIEW: new (mobile)
      filesHint: "សូមរក្សាទុកឯកសារដែលអ្នកទទួល មុនពេលបញ្ចប់វគ្គ។", // REVIEW: new (mobile)
      useDefaultServer: "ប្រើម៉ាស៊ីនមេរបស់ KOOMPI", // REVIEW: new (mobile)
      clipboardSyncHint: "អត្ថបទដែលចម្លងនៅម្ខាងទៀត មកដល់ឧបករណ៍នេះដោយស្វ័យប្រវត្តិ", // REVIEW: new (mobile)
      startFailed: "KOOMPI Remote មិនអាចចាប់ផ្ដើមបានទេ។ សូមបិទ រួចបើកវាម្ដងទៀត។", // REVIEW: new (mobile)
      licences: "KOOMPI Remote ប្រើពុម្ពអក្សរ Lexend និង Kantumruy Pro (SIL OFL 1.1) និងរូបតំណាង Gravity UI (MIT)។", // REVIEW: new (mobile)
    },
    {
      clipboard_too_large: "អត្ថបទក្នុងក្ដារតម្បៀតខ្ទាស់វែងពេក", // REVIEW: new (mobile)
      no_file: "ឯកសារនោះលែងមានហើយ។", // REVIEW: new (mobile)
      not_started: "KOOMPI Remote មិនអាចចាប់ផ្ដើមបានទេ។ សូមបិទ រួចបើកវាម្ដងទៀត។", // REVIEW: new (mobile)
    },
  ),
  en: table(
    en,
    {
      thisDevice: "This device",
      thisDeviceHint: "Shown to the people you connect to.",
      privacyPolicy: "Privacy policy",
      viewerOnly: "This app controls other computers. Nobody can control this phone or tablet.",
      touchMode: "Touch",
      direct: "Direct",
      directHint: "Clicks where you touch",
      trackpad: "Trackpad",
      trackpadHint: "Slide a finger to move the pointer, as on a laptop",
      gestures:
        "Tap to click. Hold to right-click. Hold, then drag to move things. Slide two fingers to scroll. Pinch to zoom.",
      addressZero: "An address never starts with 0.",
      padHint: "Drag to move the pointer. Tap to click. Two fingers to scroll.",
      wholeScreen: "Show the whole screen",
      more: "More",
      hideControls: "Hide controls",
      showControls: "Show controls",
      endTitle: "End this session?",
      endBody: "Files you haven't saved will be lost.",
      stay: "Stay connected",
      saveFile: "Save file…",
      fileSaved: "File saved",
      filesHint: "Save the files you receive before you end the session.",
      useDefaultServer: "Use KOOMPI's server",
      clipboardSyncHint: "Text copied on the other computer arrives here by itself",
      startFailed: "KOOMPI Remote couldn't start. Close it and open it again.",
      licences: "KOOMPI Remote uses the fonts Lexend and Kantumruy Pro (SIL OFL 1.1) and Gravity UI icons (MIT).",
    },
    {
      clipboard_too_large: "The clipboard text is too long",
      no_file: "That file isn't here any more.",
      not_started: "KOOMPI Remote couldn't start. Close it and open it again.",
    },
  ),
};

const keys = Object.keys(tables.en);
for (const [language, strings] of Object.entries(tables)) {
  const odd = [...new Set([...keys, ...Object.keys(strings)])].filter(
    (key) => !(key in strings) || !(key in tables.en),
  );
  if (odd.length) throw new Error(`${language}: missing or extra: ${odd.join(", ")}`);
  for (const key of keys) {
    const holes = (text: unknown) => [...JSON.stringify(text).matchAll(/\{[a-z]+\}/g)].map(String).sort().join();
    if (holes(strings[key]) !== holes(tables.en[key])) throw new Error(`${language}.${key}: other placeholders`);
  }
}

const shape = `// Written by text/build.ts. Don't edit.
type Code = { code: string, text: string }
type Strings = {
${keys.map((key) => `  ${key}: ${typeof tables.en[key] === "string" ? "string" : "Code[64]"},`).join("\n")}
}

data km: Strings from "./km.json"
data en: Strings from "./en.json"
`;

const here = import.meta.dir;
const files = {
  "strings.contract": shape,
  "km.json": `${JSON.stringify(tables.km, null, 1)}\n`,
  "en.json": `${JSON.stringify(tables.en, null, 1)}\n`,
};
let stale = false;
for (const [name, text] of Object.entries(files)) {
  const file = Bun.file(`${here}/${name}`);
  if ((await file.exists()) && (await file.text()) === text) continue;
  stale = true;
  if (!process.argv.includes("--check")) await Bun.write(file, text);
}
if (process.argv.includes("--check") && stale) {
  console.error("The wording changed: run `bun text/build.ts`.");
  process.exit(1);
}
