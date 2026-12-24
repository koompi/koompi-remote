/*
 * Khmer UI strings — reviewed for natural, modern Cambodian Khmer.
 *
 * Glossary (keep these consistent everywhere):
 *   address / ID (9-digit number) ... លេខសម្គាល់
 *   address book .................... បញ្ជីឧបករណ៍
 *   session ......................... វគ្គ
 *   connection / connect ............ ការតភ្ជាប់ / ភ្ជាប់
 *   password ........................ ពាក្យសម្ងាត់
 *   unattended access ............... ការចូលប្រើពេលគ្មានអ្នកនៅ
 *   rendezvous server ............... ម៉ាស៊ីនមេតភ្ជាប់
 *   device / remote device .......... ឧបករណ៍ / ឧបករណ៍ពីចម្ងាយ
 *   the other side (peer) ........... ម្ខាងទៀត
 *   clipboard ....................... ក្ដារតម្បៀតខ្ទាស់
 *   permission ...................... សិទ្ធិ
 *   accept / dismiss (decline) ...... ទទួលយក / បដិសេធ
 *   (identity) key / fingerprint .... កូនសោ / ស្នាមសម្គាល់កូនសោ
 *   file / folder / disk ............ ឯកសារ / ថត / ថាស  (REVIEW: added with file transfer)
 *   send / receive (a file) ......... ផ្ញើ / ទទួល
 *   update / version ................ ធ្វើបច្ចុប្បន្នភាព / កំណែ  (REVIEW: added with updates)
 *   restart / download / install .... ចាប់ផ្ដើមឡើងវិញ / ទាញយក / ដំឡើង
 *   (anonymous) usage counts ........ ស្ថិតិប្រើប្រាស់ (ដោយអនាមិក)  (REVIEW: added with usage counts)
 *   report a problem / report ....... រាយការណ៍បញ្ហា / របាយការណ៍  (REVIEW: added with problem reports)
 *
 * "KOOMPI Remote", macOS pane names (System Settings, Screen Recording,
 * Accessibility), the Downloads folder and key names (Ctrl, Enter…) stay in
 * Latin script: that is what users see on their keyboards and in the
 * untranslated operating system.
 * Peer IDs, fps/kbps, ms, file sizes (KB, MB, GB) and other technical numbers
 * stay in Latin digits.
 */
import type { Strings } from "./en";

export const km: Strings = {
  app: {
    name: "KOOMPI Remote",
    home: "ទំព័រដើម",
    sessionsLabel: "វគ្គដែលកំពុងបើក",
    settings: "ការកំណត់",
    closeTab: (name) => `បិទ ${name}`,
  },

  network: {
    online: "អនឡាញ",
    connecting: "កំពុងភ្ជាប់",
    offline: "អហ្វឡាញ",
    tooltip: (server) => `ម៉ាស៊ីនមេតភ្ជាប់៖ ${server}`,
  },

  common: {
    cancel: "បោះបង់",
    close: "បិទ",
    save: "រក្សាទុក",
    saved: "បានរក្សាទុក",
    remove: "ដកចេញ",
    delete: "លុប",
    edit: "កែសម្រួល",
    copy: "ចម្លង",
    copied: "បានចម្លងទៅក្ដារតម្បៀតខ្ទាស់",
    connect: "ភ្ជាប់",
    retry: "សាកល្បងម្ដងទៀត",
    apply: "អនុវត្ត",
    unknown: "មិនស្គាល់",
    justNow: "អម្បាញ់មិញ",
    showPassword: "បង្ហាញពាក្យសម្ងាត់",
    hidePassword: "លាក់ពាក្យសម្ងាត់",
  },

  time: {
    minutesAgo: (n) => `${n} នាទីមុន`,
    hoursAgo: (n) => `${n} ម៉ោងមុន`,
    yesterday: "ម្សិលមិញ",
    daysAgo: (n) => `${n} ថ្ងៃមុន`,
    months: ["មករា", "កុម្ភៈ", "មីនា", "មេសា", "ឧសភា", "មិថុនា", "កក្កដា", "សីហា", "កញ្ញា", "តុលា", "វិច្ឆិកា", "ធ្នូ"],
    date: (day, month, year) => `${day} ${month} ${year}`,
  },

  home: {
    getHelp: "ទទួលជំនួយ",
    getHelpHint: "ប្រាប់លេខសម្គាល់នេះទៅអ្នកដែលជួយអ្នក។",
    helpSomeone: "ជួយអ្នកផ្សេង",
    yourDevices: "ឧបករណ៍របស់អ្នក",
    yourId: "លេខសម្គាល់របស់អ្នក",
    idPending: "កំពុងទាញយកលេខសម្គាល់របស់អ្នក…",
    idOffline: "លេខសម្គាល់របស់អ្នកនឹងបង្ហាញនៅពេលអនឡាញ",
    copyId: "ចម្លងលេខសម្គាល់",
    unattended: "ការចូលប្រើពេលគ្មានអ្នកនៅ",
    unattendedStateOn: "បើក",
    unattendedStateOff: "បិទ",
    setPassword: "កំណត់ពាក្យសម្ងាត់",
    changePassword: "ប្ដូរ",
    incomingDisabled: "ការភ្ជាប់ចូលត្រូវបានបិទ",

    remoteDeviceHint: "បញ្ចូលលេខសម្គាល់ដែលបង្ហាញនៅលើកុំព្យូទ័រម្ខាងទៀត។",
    addressPlaceholder: "123 456 789",
    addressInvalid: "លេខសម្គាល់មាន 9 ខ្ទង់ ឧ. 123 456 789",
    addPassword: "ប្រើពាក្យសម្ងាត់",
    passwordLabel: "ពាក្យសម្ងាត់",
    suggestions: "ឧបករណ៍ណែនាំ",
    favourites: "ចំណូលចិត្ត",
    fromAddressBook: "បញ្ជីឧបករណ៍",
    fromRecent: "ថ្មីៗ",

    recent: "ថ្មីៗ",
    addressBook: "បញ្ជីឧបករណ៍",
    recentEmptyTitle: "មិនទាន់មានការតភ្ជាប់ថ្មីៗទេ",
    recentEmpty: "កុំព្យូទ័រដែលអ្នកបានភ្ជាប់នឹងបង្ហាញនៅទីនេះ។",
  },

  koompiApps: {
    title: "កម្មវិធីផ្សេងទៀតពី KOOMPI",
    planned: "គ្រោងនឹងមាន",
    previous: "មុន",
    next: "បន្ទាប់",
    itemLabel: (name, tagline, planned) =>
      `${name}៖ ${tagline}។${planned ? " គ្រោងនឹងមាន។" : ""} បើកក្នុងកម្មវិធីរុករកអ៊ីនធឺណិតរបស់អ្នក។`,
  },

  products: {
    seeAll: "មើលទាំងអស់",
    seeAllLabel: "មើលទាំងអស់ — ផលិតផល KOOMPI",
    seeAllProducts: "មើលផលិតផល KOOMPI",
    back: "ទំព័រដើម",
    backLabel: "ត្រឡប់ទៅទំព័រដើម",
    title: "ផលិតផល KOOMPI",
    lead: "កម្មវិធី បន្ទប់កុំព្យូទ័រសាលារៀន និងម៉ាស៊ីនកុំព្យូទ័រ ពី KOOMPI ដែលជាក្រុមហ៊ុនបច្ចេកវិទ្យានៅកម្ពុជា។",
    software: "កម្មវិធី",
    schools: "សម្រាប់សាលារៀន",
    computers: "កុំព្យូទ័រ",
    from: (usd) => `ចាប់ពី $${usd}`,
    perMinistation: (usd) => `ចាប់ពី $${usd} ក្នុងមួយ Ministation`,
    pricesNote: "តម្លៃចាប់ផ្ដើមជាដុល្លារអាមេរិក។ តម្លៃបច្ចុប្បន្នមាននៅលើគេហទំព័រ។", // REVIEW: date removed (the list now updates online)
    estimate: "ប៉ាន់ស្មានតម្លៃ",
    visitSite: "ចូលមើល koompi.com",
    cardLabel: (name, price, host) => `${name}${price ? ` (${price})` : ""}។ បើក ${host} ក្នុងកម្មវិធីរុករកអ៊ីនធឺណិតរបស់អ្នក។`,
  },

  recent: {
    actions: (name) => `សកម្មភាពសម្រាប់ ${name}`,
    addToAddressBook: "បន្ថែមទៅបញ្ជីឧបករណ៍",
    inAddressBook: "មានក្នុងបញ្ជីឧបករណ៍ហើយ",
    remove: "ដកចេញពីបញ្ជីថ្មីៗ",
    removed: "បានដកចេញពីបញ្ជីថ្មីៗ",
    noPreview: "គ្មានរូបភាពបង្ហាញ",
    inSession: "បានភ្ជាប់",
  },

  contacts: {
    search: "ស្វែងរកក្នុងបញ្ជីឧបករណ៍",
    searchPlaceholder: "ស្វែងរកតាមឈ្មោះ លេខសម្គាល់ ឬស្លាក",
    filter: "តម្រង",
    all: "ទាំងអស់",
    favourites: "ចំណូលចិត្ត",
    add: "បន្ថែមឧបករណ៍",
    empty: "មិនទាន់មានឧបករណ៍ក្នុងបញ្ជីទេ",
    emptyHint: "រក្សាទុកឧបករណ៍ដែលអ្នកភ្ជាប់ញឹកញាប់។",
    noMatches: "រកមិនឃើញឧបករណ៍ដែលត្រូវនឹងការស្វែងរកទេ",
    colName: "ឈ្មោះ",
    colAddress: "លេខសម្គាល់",
    colTags: "ស្លាក",
    colLastSeen: "ភ្ជាប់ចុងក្រោយ",
    colActions: "សកម្មភាព",
    never: "មិនធ្លាប់",
    favourite: "ចំណូលចិត្ត",
    toggleFavourite: (name) => `ដាក់ ${name} ជាចំណូលចិត្ត`,
    actions: (name) => `សកម្មភាពសម្រាប់ ${name}`,
    deleteConfirmTitle: "ដកចេញពីបញ្ជីឧបករណ៍?",
    deleteConfirmBody: (name) => `${name} នឹងត្រូវដកចេញពីបញ្ជីឧបករណ៍របស់អ្នក។ ប្រវត្តិវគ្គថ្មីៗនឹងនៅតែរក្សាទុកដដែល។`,
    deleted: "បានដកឧបករណ៍ចេញ",
    editTitle: "កែសម្រួលឧបករណ៍",
    addTitle: "បន្ថែមឧបករណ៍",
    alias: "ឈ្មោះ",
    aliasPlaceholder: "ឧ. iMac ការិយាល័យ",
    address: "លេខសម្គាល់",
    tags: "ស្លាក",
    tagsPlaceholder: "បញ្ចូលស្លាក រួចចុច Enter",
    tagsHint: "ប្រើស្លាកដូចជា ការិយាល័យ គ្រួសារ ឬបន្ទប់កុំព្យូទ័រ ដើម្បីដាក់ឧបករណ៍ជាក្រុម។",
    removeTag: "ដកស្លាកចេញ",
    markFavourite: "បង្ហាញក្នុងចំណូលចិត្ត",
    duplicate: "លេខសម្គាល់នេះមានក្នុងបញ្ជីឧបករណ៍រួចហើយ",
    saved: "បានធ្វើបច្ចុប្បន្នភាពបញ្ជីឧបករណ៍",
  },

  notices: {
    offlineTitle: "មិនអាចភ្ជាប់ទៅម៉ាស៊ីនមេ KOOMPI បានទេ",
    offlineBody: "សូមពិនិត្យការតភ្ជាប់អ៊ីនធឺណិតរបស់អ្នក ឬអាសយដ្ឋានម៉ាស៊ីនមេក្នុងការកំណត់។",
    retry: "សាកល្បងម្ដងទៀត",
    permissionsTitle: "អនុញ្ញាតឱ្យចែករំលែកអេក្រង់លើ Mac នេះ",
    permissionsBody: (names) => `សូមបើក ${names}។`,
    and: " និង ",
    openSettings: "បើក System Settings",
    linuxTitle: "អនុញ្ញាតឱ្យចែករំលែកអេក្រង់លើកុំព្យូទ័រនេះ", // REVIEW: new (Linux)
    linuxBody: "កុំព្យូទ័រនឹងសួរតែម្ដង។ សូមជ្រើសរើសអេក្រង់របស់អ្នក រួចអនុញ្ញាតឱ្យបញ្ជា។", // REVIEW: new (Linux)
    linuxAllow: "អនុញ្ញាត", // REVIEW: new (Linux)
    linuxSeeOnlyTitle: "អ្នកផ្សេងមើលឃើញអេក្រង់នេះ ប៉ុន្តែមិនអាចបញ្ជាបានទេ", // REVIEW: new (Linux)
    linuxSeeOnlyBody: "សូមអនុញ្ញាតម្ដងទៀត រួចបើកការបញ្ជាពីចម្ងាយ។", // REVIEW: new (Linux)
    screenRecording: "Screen Recording",
    accessibility: "Accessibility",
    later: "ពេលក្រោយ",
  },

  updates: {
    readyTitle: (version) => `KOOMPI Remote ${version} រួចរាល់ហើយ`, // REVIEW: new (updates)
    readyBody: "ចាប់ផ្ដើម KOOMPI Remote ឡើងវិញ ដើម្បីប្រើកំណែថ្មីនេះ។", // REVIEW: new (updates)
    finishSession: "សូមបញ្ចប់វគ្គរបស់អ្នកជាមុនសិន។", // REVIEW: new (updates)
    // Shorter than the English ("Restart to update"); the title and body say it updates.
    restart: "ចាប់ផ្ដើមឡើងវិញ", // REVIEW: new (updates)
    whatsNew: "មានអ្វីថ្មី", // REVIEW: new (updates)
    later: "ពេលក្រោយ", // REVIEW: new (updates)
    restartingTitle: "កំពុងចាប់ផ្ដើមឡើងវិញ ដើម្បីធ្វើបច្ចុប្បន្នភាព…", // REVIEW: new (updates)
    restartingBody: "KOOMPI Remote នឹងបិទ ហើយបើកឡើងវិញដោយខ្លួនឯង។", // REVIEW: new (updates)
    failedTitle: "មិនអាចធ្វើបច្ចុប្បន្នភាព KOOMPI Remote បានទេ", // REVIEW: new (updates)
    version: (version) => `កំណែ ${version}`, // REVIEW: new (updates)
    autoHint: "KOOMPI Remote ពិនិត្យរកកំណែថ្មីដោយខ្លួនឯង ហើយសួរអ្នកជាមុនសិន មុនពេលដំឡើង។", // REVIEW: new (updates)
    check: "ពិនិត្យរកកំណែថ្មី", // REVIEW: new (updates)
    checking: "កំពុងពិនិត្យរកកំណែថ្មី…", // REVIEW: new (updates)
    upToDate: "អ្នកកំពុងប្រើកំណែថ្មីបំផុត", // REVIEW: new (updates)
    lastChecked: (when) => `ពិនិត្យចុងក្រោយ៖ ${when}`, // REVIEW: new (updates)
    downloading: (version) => `កំពុងទាញយកកំណែ ${version}…`, // REVIEW: new (updates)
    downloadProgress: (done, total) => `${done} / ${total}`, // REVIEW: new (updates)
    ready: (version) => `កំណែ ${version} រួចរាល់ហើយ`, // REVIEW: new (updates)
    settingsLabel: "ការកំណត់ (មានកំណែថ្មីរួចរាល់)", // REVIEW: new (updates)
    notesFailed: "មិនអាចបើកព័ត៌មានអំពីកំណែថ្មីបានទេ", // REVIEW: new (updates)
  },

  updateErrors: {
    offline: "មិនអាចពិនិត្យរកកំណែថ្មីបានទេ។ សូមពិនិត្យការតភ្ជាប់អ៊ីនធឺណិតរបស់អ្នក។", // REVIEW: new (updates)
    bad_signature:
      "មិនអាចបញ្ជាក់ថាឯកសារដែលបានទាញយកមកពី KOOMPI ពិតប្រាកដទេ ដូច្នេះវាមិនត្រូវបានដំឡើងទេ។ KOOMPI Remote នឹងសាកល្បងម្ដងទៀតនៅពេលក្រោយ។", // REVIEW: new (updates)
    session_active: "សូមបញ្ចប់វគ្គរបស់អ្នកជាមុនសិន។", // REVIEW: new (updates)
    failed: "មិនអាចបញ្ចប់ការធ្វើបច្ចុប្បន្នភាពបានទេ។ KOOMPI Remote នឹងសាកល្បងម្ដងទៀតនៅពេលក្រោយ។", // REVIEW: new (updates)
  },

  session: {
    connectingTitle: "កំពុងភ្ជាប់",
    connectingTo: (who) => `កំពុងតភ្ជាប់ដោយអ៊ិនគ្រីបទៅ ${who}…`,
    awaitingTitle: "កំពុងរង់ចាំការយល់ព្រម",
    awaitingBody: (who) => `សូមប្រាប់អ្នកនៅ ${who} ឱ្យចុចទទួលយកសំណើលើអេក្រង់របស់គេ។`,
    authenticatingTitle: "កំពុងពិនិត្យពាក្យសម្ងាត់",
    authenticatingBody: "កំពុងផ្ទៀងផ្ទាត់ពាក្យសម្ងាត់…",
    failedTitle: "មិនអាចភ្ជាប់បានទេ",
    closedTitle: "វគ្គបានបញ្ចប់",
    detail: (text) => `ព័ត៌មានលម្អិត៖ ${text}`,
    reconnect: "ភ្ជាប់ម្ដងទៀត",
    closeTab: "បិទផ្ទាំង",
    cancel: "បោះបង់",
    waitingForVideo: "កំពុងរង់ចាំរូបភាពដំបូង…",
    remoteScreen: (who) => `អេក្រង់របស់ ${who}`,
    releaseHint: "ចុច Esc ឱ្យជាប់ ដើម្បីចេញពីអេក្រង់ម្ខាងទៀត មកកាន់ប៊ូតុងបញ្ជាវគ្គ។",
    viewOnly: "មើលតែប៉ុណ្ណោះ",
    viewOnlyHint: "អ្នកប្រើម្ខាងទៀតមិនបានអនុញ្ញាតឱ្យបញ្ជាកណ្ដុរ និងក្ដារចុចទេ។",
    encrypted: "អ៊ិនគ្រីបពីចុងដល់ចុង",
    securityInfo: "សុវត្ថិភាពការតភ្ជាប់",
    fingerprintTitle: "កូនសោសុវត្ថិភាពរបស់ឧបករណ៍ម្ខាងទៀត",
    fingerprintHint: "ដើម្បីប្រាកដថាគ្មាននរណាចូលស្ទាក់កណ្ដាល សូមពិនិត្យឱ្យឃើញលេខកូដដូចគ្នាជាមួយម្ខាងទៀត នៅក្នុង ការកំណត់ › អំពី។",
    fingerprintPending: "មិនទាន់ផ្ទៀងផ្ទាត់",
    endedToast: (who) => `វគ្គជាមួយ ${who} បានបញ្ចប់`,
    failedToast: (who) => `មិនអាចភ្ជាប់ទៅ ${who} បានទេ`,

    passwordTitle: "ត្រូវការពាក្យសម្ងាត់",
    passwordBody: (who) => `${who} ត្រូវបានការពារដោយពាក្យសម្ងាត់។`,
    passwordLabel: "ពាក្យសម្ងាត់",
    passwordSubmit: "ដោះសោ",
    passwordAskInstead: "បោះបង់",
  },

  toolbar: {
    label: "របារបញ្ជាវគ្គ",
    screenQuality: "អេក្រង់ និងគុណភាព",
    screen: "អេក្រង់",
    keyboardClipboard: "ក្ដារចុច និងក្ដារតម្បៀតខ្ទាស់",
    keyboard: "ក្ដារចុច",
    end: "បញ្ចប់",
    endSession: "បញ្ចប់វគ្គ",
    display: "អេក្រង់",
    displayPrimary: "ចម្បង",
    quality: "គុណភាព",
    qualitySpeed: "លឿន",
    qualitySpeedHint: "កម្រិតច្បាស់ទាប ចលនារលូនបំផុត",
    qualityBalanced: "តុល្យភាព",
    qualityBalancedHint: "ល្អសម្រាប់ការតភ្ជាប់ភាគច្រើន",
    qualityBest: "ល្អបំផុត",
    qualityBestHint: "កម្រិតច្បាស់ដើម ត្រូវការអ៊ីនធឺណិតលឿន",
    scaling: "ទំហំបង្ហាញ",
    fit: "សមបង្អួច",
    fitHint: "ពង្រីក ឬបង្រួមឱ្យសមនឹងបង្អួច",
    actual: "1:1",
    actualHint: "ទំហំពិត (1 ភីកសែលអេក្រង់ម្ខាងទៀត ស្មើ 1 ភីកសែលអេក្រង់អ្នក)",
    clipboard: "សមកាលកម្មក្ដារតម្បៀតខ្ទាស់",
    clipboardOn: "សមកាលកម្មក្ដារតម្បៀតខ្ទាស់កំពុងបើក",
    clipboardOff: "សមកាលកម្មក្ដារតម្បៀតខ្ទាស់កំពុងបិទ",
    clipboardDenied: "អ្នកប្រើម្ខាងទៀតមិនបានអនុញ្ញាតឱ្យប្រើក្ដារតម្បៀតខ្ទាស់ទេ",
    chat: "ជជែក",
    keys: "ផ្ញើគ្រាប់ចុច",
    fullscreen: "ពេញអេក្រង់",
    exitFullscreen: "ចេញពីពេញអេក្រង់",
    stats: (fps, rate, latency) => `${Math.round(fps)} fps · ${rate} · ${latency}`,
    latencyUnknown: "– ms",
  },

  keys: {
    sectionSystem: "ប្រព័ន្ធ",
    sectionClipboard: "ក្ដារតម្បៀតខ្ទាស់",
    ctrlAltDel: "អេក្រង់សុវត្ថិភាព",
    ctrlShiftEsc: "Task Manager",
    altTab: "ប្ដូរកម្មវិធី",
    altF4: "បិទបង្អួច",
    winL: "ចាក់សោអេក្រង់",
    super: "គ្រាប់ចុច Windows / Super",
    cmdSpace: "Spotlight",
    cmdTab: "ប្ដូរកម្មវិធី (macOS)",
    printScreen: "ថតរូបអេក្រង់",
    sendClipboard: "ផ្ញើអត្ថបទក្នុងក្ដារតម្បៀតខ្ទាស់របស់ខ្ញុំ",
    sendClipboardHint: "ដាក់ចូលក្ដារតម្បៀតខ្ទាស់ម្ខាងទៀត",
    clipboardEmpty: "ក្ដារតម្បៀតខ្ទាស់របស់អ្នកគ្មានអត្ថបទទេ",
    clipboardSent: "បានផ្ញើអត្ថបទក្ដារតម្បៀតខ្ទាស់",
    clipboardUnavailable: "មិនអាចអានក្ដារតម្បៀតខ្ទាស់បានទេ",
  },

  chat: {
    title: "ជជែក",
    open: "បើកការជជែក",
    with: (who) => `ជាមួយ ${who}`,
    empty: "សារត្រូវបានអ៊ិនគ្រីបពីចុងដល់ចុង។",
    placeholder: "សរសេរសារ",
    send: "ផ្ញើ",
    you: "អ្នក",
    newMessage: (who) => `សារថ្មីពី ${who}`,
  },

  incoming: {
    title: (name) => `${name} ចង់ភ្ជាប់ចូល`,
    subtitle: (id, os) => `${id} · ${os}`,
    permissionsTitle: "អនុញ្ញាតឱ្យវគ្គនេះ",
    view: "មើលអេក្រង់",
    viewHint: "រួមបញ្ចូលជានិច្ច",
    control: "បញ្ជាកណ្ដុរ និងក្ដារចុច",
    clipboard: "ប្រើក្ដារតម្បៀតខ្ទាស់",
    files: "ផ្ទេរឯកសារ",
    filesHint: "ទាំងសងខាង។ ឯកសារត្រូវបានរក្សាទុកក្នុង Downloads ហើយមិនបើកដោយស្វ័យប្រវត្តិទេ។", // REVIEW: new (file transfer)
    notRequested: "មិនបានស្នើសុំ",
    accept: "ទទួលយក",
    dismiss: "បដិសេធ",
    countdown: (s) => `បដិសេធដោយស្វ័យប្រវត្តិក្នុង ${s} វិនាទី`,
    timeLeft: "ពេលវេលានៅសល់សម្រាប់ឆ្លើយតប",
    cancelled: "សំណើភ្ជាប់ត្រូវបានដកវិញ ឬអស់ពេលហើយ",
    queued: (n) => `មាន ${n} ទៀតកំពុងរង់ចាំ`,
  },

  hostBanner: {
    regionLabel: "វគ្គដែលកំពុងបញ្ជាឧបករណ៍នេះ",
    title: (who) => `${who} កំពុងភ្ជាប់មកឧបករណ៍នេះ`,
    since: (time) => `តាំងពី ${time}`,
    control: "បញ្ជា",
    clipboard: "ក្ដារតម្បៀតខ្ទាស់",
    files: "ឯកសារ", // REVIEW: new (file transfer)
    sendFiles: "ផ្ញើឯកសារ", // REVIEW: new (file transfer)
    end: "បញ្ចប់វគ្គ",
    ended: (who) => `វគ្គជាមួយ ${who} បានបញ្ចប់`,
  },

  // REVIEW: new (administrator apps)
  admin: {
    label: "កម្មវិធីដែលបើកជា administrator",
    hintOn: "អ្នកផ្សេងអាចបញ្ជាកម្មវិធីដែលបើកជា administrator ដូចជា Windows Terminal (Admin) រហូតដល់អ្នកបិទ KOOMPI Remote។",
    hintAvailable: "អ្នកផ្សេងមិនអាចចុច ឬវាយអក្សរក្នុងកម្មវិធីដែលបើកជា administrator ដូចជា Windows Terminal (Admin) បានទេ លុះត្រាតែអ្នកចាប់ផ្ដើម KOOMPI Remote ឡើងវិញជា administrator។",
    hintStandard: "អ្នកផ្សេងមិនអាចចុច ឬវាយអក្សរក្នុងកម្មវិធីដែលបើកជា administrator បានទេ។ ដើម្បីអនុញ្ញាត សូមចូល Windows ដោយប្រើគណនី administrator។",
    hintAlwaysOn: "អ្នកផ្សេងអាចបញ្ជាកម្មវិធីដែលបើកជា administrator ដូចជា Windows Terminal (Admin)។", // REVIEW: new (administrator apps)
    always: "បើកជា administrator ជានិច្ច", // REVIEW: new (administrator apps)
    alwaysHint: "Windows មិនសួររាល់ដងទេ។ បើអ្នកបិទវា ការប្ដូរនេះចាប់ផ្ដើមពេលអ្នកបើក KOOMPI Remote លើកក្រោយ។", // REVIEW: new (administrator apps)
    on: "បើក",
    off: "បិទ",
    askTitle: "ឱ្យអ្នកជួយបញ្ជាកម្មវិធី administrator ឬ?", // REVIEW: new (administrator apps)
    askBody: "ដូចជា Windows Terminal (Admin)។ អ្នកអាចប្ដូរពេលក្រោយក្នុង ការកំណត់ › សិទ្ធិ។", // REVIEW: new (administrator apps)
    notNow: "កុំទាន់", // REVIEW: new (administrator apps)
    allow: "អនុញ្ញាតកម្មវិធី administrator",
    confirmTitle: "ចាប់ផ្ដើមឡើងវិញជា administrator?",
    confirmAlwaysTitle: "អនុញ្ញាតកម្មវិធី administrator?", // REVIEW: new (administrator apps)
    confirmAlways: "ចាប់ពីពេលនេះ KOOMPI Remote បើកជា administrator ជានិច្ចលើកុំព្យូទ័រនេះ។ អ្នកអាចបិទវាក្នុង ការកំណត់ › សិទ្ធិ។", // REVIEW: new (administrator apps)
    confirmAllow: "អនុញ្ញាត", // REVIEW: new (administrator apps)
    confirmBody:
      "បន្ទាប់មក ម្ខាងទៀតអាចបញ្ជាអ្វីៗទាំងអស់លើកុំព្យូទ័រនេះ រួមទាំងកម្មវិធីដែលបើកជា administrator។ សូមធ្វើបែបនេះសម្រាប់តែមនុស្សដែលអ្នកទុកចិត្តប៉ុណ្ណោះ។",
    confirmSteps: "ចុច Yes ពេល Windows សួរ។ វគ្គដែលកំពុងបើកនឹងបញ្ចប់ ដូច្នេះម្ខាងទៀតត្រូវភ្ជាប់មកម្ដងទៀត។ លេខសម្គាល់របស់អ្នកនៅដដែល។",
    confirm: "ចាប់ផ្ដើមឡើងវិញ",
    declined: "មិនបានចាប់ផ្ដើមឡើងវិញទេ៖ មិនបានចុច Yes ក្នុងផ្ទាំងរបស់ Windows",
  },

  files: {
    title: "ឯកសារ", // REVIEW: new (file transfer)
    buttonLabel: (n) => (n > 0 ? `ឯកសារ (${n} កំពុងដំណើរការ)` : "ឯកសារ"), // REVIEW: new (file transfer)
    send: "ផ្ញើឯកសារ…", // REVIEW: new (file transfer)
    dragHint: "អ្នកក៏អាចអូសឯកសារមកទម្លាក់លើអេក្រង់ម្ខាងទៀតបានដែរ។", // REVIEW: new (file transfer)
    savedHint: "ឯកសារដែលគេផ្ញើមកអ្នក ត្រូវបានរក្សាទុកក្នុងថត Downloads។", // REVIEW: new (file transfer)
    listLabel: "ឯកសារក្នុងវគ្គនេះ", // REVIEW: new (file transfer)
    emptyTitle: "មិនទាន់មានឯកសារទេ", // REVIEW: new (file transfer)
    emptyBody: "ឯកសារដែលអ្នកផ្ញើ ឬទទួលក្នុងវគ្គនេះ នឹងបង្ហាញនៅទីនេះ។", // REVIEW: new (file transfer)
    notAllowedTitle: (who) => `${who} មិនបានអនុញ្ញាតឱ្យផ្ទេរឯកសារទេ`, // REVIEW: new (file transfer)
    notAllowedBody: "សូមប្រាប់គេឱ្យបើក «ឯកសារ» នៅផ្នែកខាងលើអេក្រង់របស់គេ។", // REVIEW: new (file transfer)
    offTitle: "ការផ្ទេរឯកសារកំពុងបិទ", // REVIEW: new (file transfer)
    offBody: "បើកវា ដើម្បីផ្ញើ និងទទួលឯកសារក្នុងវគ្គនេះ។", // REVIEW: new (file transfer)
    turnOn: "បើក", // REVIEW: new (file transfer)
    sent: "បានផ្ញើ", // REVIEW: new (file transfer)
    received: "បានទទួល", // REVIEW: new (file transfer)
    waiting: "កំពុងរង់ចាំ", // REVIEW: new (file transfer)
    sendingNow: "កំពុងផ្ញើ", // REVIEW: new (file transfer)
    receivingNow: "កំពុងទទួល", // REVIEW: new (file transfer)
    progress: (done, total) => `${done} / ${total}`, // REVIEW: new (file transfer)
    savedTo: "បានរក្សាទុកក្នុង Downloads", // REVIEW: new (file transfer)
    savedAs: (name) => `បានរក្សាទុកក្នុង Downloads ជា ${name}`, // REVIEW: new (file transfer)
    cancel: "បោះបង់", // REVIEW: new (file transfer)
    cancelLabel: (name) => `បោះបង់ ${name}`, // REVIEW: new (file transfer)
    showInFolder: "បង្ហាញក្នុងថត", // REVIEW: new (file transfer)
    sending: (name) => `កំពុងផ្ញើ ${name}`, // REVIEW: new (file transfer)
    receiving: (name) => `កំពុងទទួល ${name}`, // REVIEW: new (file transfer)
    dropTitle: (who) => `ទម្លាក់ទីនេះ ដើម្បីផ្ញើទៅ ${who}`, // REVIEW: new (file transfer)
    // Khmer has no plural forms.
    dropCount: (n) => `ឯកសារ ${n}`, // REVIEW: new (file transfer)
    // Follows "ឯកសារ 2 ·", so the subject is not repeated.
    dropBody: "នឹងត្រូវបានរក្សាទុកក្នុងថត Downloads នៅកុំព្យូទ័រម្ខាងទៀត។", // REVIEW: new (file transfer)
    dropNotConnected: "អាចផ្ញើឯកសារបាន នៅពេលវគ្គភ្ជាប់រួច។", // REVIEW: new (file transfer)
    savedToast: (name) => `បានរក្សាទុក ${name} ក្នុង Downloads`, // REVIEW: new (file transfer)
    savedManyToast: (n) => `បានរក្សាទុកឯកសារ ${n} ក្នុង Downloads`, // REVIEW: new (file transfer)
    from: (who) => `ពី ${who}`, // REVIEW: new (file transfer)
    sendFailedToast: (name) => `មិនអាចផ្ញើ ${name} បានទេ`, // REVIEW: new (file transfer)
    sendFailedManyToast: (n) => `មិនអាចផ្ញើឯកសារ ${n} បានទេ`, // REVIEW: new (file transfer)
    receiveFailedToast: (name) => `មិនអាចទទួល ${name} បានទេ`, // REVIEW: new (file transfer)
    receiveFailedManyToast: (n) => `មិនអាចទទួលឯកសារ ${n} បានទេ`, // REVIEW: new (file transfer)
  },

  transferReasons: {
    send: {
      cancelled: "អ្នកបានបោះបង់។", // REVIEW: new (file transfer)
      peer_cancelled: "ម្ខាងទៀតបានបោះបង់។", // REVIEW: new (file transfer)
      not_allowed: "មិនអនុញ្ញាតឱ្យផ្ទេរឯកសារក្នុងវគ្គនេះទេ។", // REVIEW: new (file transfer)
      too_many: "កុំព្យូទ័រម្ខាងទៀតកំពុងទទួលឯកសារច្រើនពេក។ សូមរង់ចាំបន្តិច រួចសាកល្បងម្ដងទៀត។", // REVIEW: new (file transfer)
      folder: "មិនទាន់អាចផ្ញើថតបានទេ។ សូមផ្ញើឯកសារដែលនៅក្នុងថតនោះជំនួសវិញ។", // REVIEW: new (file transfer)
      read_failed: "មិនអាចអានឯកសារនេះបានទេ។", // REVIEW: new (file transfer)
      write_failed: "កុំព្យូទ័រម្ខាងទៀតមិនអាចរក្សាទុកឯកសារបានទេ។ ថាសរបស់វាប្រហែលជាពេញ។", // REVIEW: new (file transfer)
      invalid: "ឯកសារត្រូវបានបដិសេធ ដោយសារមានអ្វីមួយមិនត្រឹមត្រូវ។", // REVIEW: new (file transfer)
      connection_lost: "វគ្គបានបញ្ចប់ មុនពេលផ្ទេរឯកសាររួចរាល់។", // REVIEW: new (file transfer)
    },
    receive: {
      cancelled: "អ្នកបានបោះបង់។", // REVIEW: new (file transfer)
      peer_cancelled: "ម្ខាងទៀតបានបោះបង់។", // REVIEW: new (file transfer)
      not_allowed: "មិនអនុញ្ញាតឱ្យផ្ទេរឯកសារក្នុងវគ្គនេះទេ។", // REVIEW: new (file transfer)
      too_many: "មានឯកសារកំពុងផ្ញើមកច្រើនពេកក្នុងពេលតែមួយ។", // REVIEW: new (file transfer)
      folder: "មិនទាន់អាចផ្ញើថតបានទេ។", // REVIEW: new (file transfer)
      read_failed: "កុំព្យូទ័រម្ខាងទៀតមិនអាចអានឯកសារនេះបានទេ។", // REVIEW: new (file transfer)
      write_failed: "មិនអាចរក្សាទុកឯកសារបានទេ។ ថាសរបស់អ្នកប្រហែលជាពេញ។", // REVIEW: new (file transfer)
      invalid: "ឯកសារត្រូវបានបដិសេធ ដោយសារមានអ្វីមួយមិនត្រឹមត្រូវ។", // REVIEW: new (file transfer)
      connection_lost: "វគ្គបានបញ្ចប់ មុនពេលផ្ទេរឯកសាររួចរាល់។", // REVIEW: new (file transfer)
    },
  },

  notifications: {
    fileReceived: "បានរក្សាទុក {file} ក្នុង Downloads", // REVIEW: new (file transfer)
  },

  shortcuts: {
    inApp: "ក្នុងកម្មវិធី", // REVIEW: new (keyboard shortcuts)
    inSession: "ក្នុងវគ្គ", // REVIEW: new (keyboard shortcuts)
    openSettings: "បើកការកំណត់", // REVIEW: new (keyboard shortcuts)
    typeAddress: "វាយលេខសម្គាល់", // REVIEW: new (keyboard shortcuts)
    typeAddressHint: "ក្នុង «ជួយអ្នកផ្សេង» នៅទំព័រដើម។", // REVIEW: new (keyboard shortcuts)
    home: "បង្ហាញទំព័រដើម", // REVIEW: new (keyboard shortcuts)
    sessionTab: "បង្ហាញផ្ទាំងវគ្គ", // REVIEW: new (keyboard shortcuts)
    sessionTabHint: "តាមលំដាប់ផ្ទាំង។", // REVIEW: new (keyboard shortcuts)
    lastTab: "បង្ហាញផ្ទាំងចុងក្រោយ", // REVIEW: new (keyboard shortcuts)
    previousTab: "បង្ហាញផ្ទាំងមុន", // REVIEW: new (keyboard shortcuts)
    nextTab: "បង្ហាញផ្ទាំងបន្ទាប់", // REVIEW: new (keyboard shortcuts)
    back: "ថយក្រោយ", // REVIEW: new (keyboard shortcuts)
    backHint: "ពីផលិតផល KOOMPI ទៅទំព័រដើម។", // REVIEW: new (keyboard shortcuts)
    takeKeyboardBack: "យកក្ដារចុចមកវិញ", // REVIEW: new (keyboard shortcuts)
    takeKeyboardBackHint: "ពេលអ្នកកំពុងបញ្ជាកុំព្យូទ័រម្ខាងទៀត គ្រប់គ្រាប់ចុចត្រូវបានផ្ញើទៅកុំព្យូទ័រនោះ។", // REVIEW: new (keyboard shortcuts)
    endSession: "បញ្ចប់វគ្គ", // REVIEW: new (keyboard shortcuts)
    endSessionHint: "ពេលក្ដារចុចត្រឡប់មកកុំព្យូទ័រនេះវិញ។", // REVIEW: new (keyboard shortcuts)
    hold: "ចុច {key} ឱ្យជាប់", // REVIEW: new (keyboard shortcuts)
    through: "ដល់", // REVIEW: new (keyboard shortcuts)
  },

  settings: {
    title: "ការកំណត់",
    tabsLabel: "ផ្នែកការកំណត់",
    general: "ទូទៅ",
    security: "សុវត្ថិភាព",
    network: "បណ្ដាញ",
    display: "ការបង្ហាញ",
    permissions: "សិទ្ធិ",
    shortcuts: "ផ្លូវកាត់ក្ដារចុច", // REVIEW: new (keyboard shortcuts)
    about: "អំពី",

    deviceName: "ឈ្មោះឧបករណ៍",
    deviceNameHint: "បង្ហាញដល់អ្នកដែលភ្ជាប់មកឧបករណ៍នេះ។",
    theme: "រូបរាង",
    themeSystem: "តាមប្រព័ន្ធ",
    themeLight: "ភ្លឺ",
    themeDark: "ងងឹត",
    language: "ភាសា",
    // REVIEW: new 2026-12-19 (background photo, as in OneLab Control), not yet read by a Khmer speaker.
    background: "ផ្ទៃខាងក្រោយ",
    backgroundBody: "រូបថតកម្ពុជានៅពីក្រោយ KOOMPI Remote។ ពណ៌ផ្ទាំងប្ដូរតាមរូបថតនោះ។",
    photoShuffle: "ថ្មីរាល់ពេលបើក",
    photoNone: "គ្មានរូបថត",
    // The place names as in OneLab Control.
    photos: {
      angkorWat: { place: "ប្រាសាទអង្គរវត្ត", where: "ខេត្តសៀមរាប" },
      bayon: { place: "ប្រាសាទបាយ័ន អង្គរធំ", where: "ខេត្តសៀមរាប" },
      taProhm: { place: "ប្រាសាទតាព្រហ្ម", where: "ខេត្តសៀមរាប" },
      banteaySrei: { place: "ប្រាសាទបន្ទាយស្រី", where: "ខេត្តសៀមរាប" },
      royalPalace: { place: "ព្រះបរមរាជវាំង", where: "រាជធានីភ្នំពេញ" },
      tonleSap: { place: "បឹងទន្លេសាប", where: "ភូមិលើទឹក" },
      sugarPalms: { place: "ដើមត្នោត", where: "ដើមឈើជាតិរបស់កម្ពុជា" },
    },

    // Anonymous usage counts (ARCHITECTURE §5.6). Every string below is machine-drafted.
    privacy: "ឯកជនភាព", // REVIEW: new (usage counts)
    usageCounts: "ផ្ញើស្ថិតិប្រើប្រាស់ដោយអនាមិក", // REVIEW: new (usage counts)
    usageCountsHint:
      "ម្ដងក្នុងមួយសប្ដាហ៍៖ កម្មវិធីត្រូវបានប្រើប៉ុណ្ណា និងហេតុអ្វីការតភ្ជាប់បរាជ័យ។ មិនដែលផ្ញើថាអ្នកភ្ជាប់ទៅនរណា ឬអ្វីដែលអ្នកវាយទេ។", // REVIEW: new (usage counts)
    usageShow: "មើលអ្វីដែលត្រូវផ្ញើ", // REVIEW: new (usage counts)
    usageFieldsTitle: "អ្វីដែលមាននៅក្នុងរបាយការណ៍", // REVIEW: new (usage counts)
    usageFields: [
      // REVIEW: new (usage counts), all four items
      "លេខចៃដន្យមួយសម្រាប់ការដំឡើងនេះ ដែលបង្កើតនៅលើកុំព្យូទ័រនេះ ហើយមិនប្រើសម្រាប់អ្វីផ្សេងទៀតឡើយ",
      "កំណែ និងភាសារបស់កម្មវិធី ព្រមទាំងប្រព័ន្ធប្រតិបត្តិការ (Windows, macOS ឬ Linux)",
      "សម្រាប់ថ្ងៃនីមួយៗដែលបានកន្លងផុត៖ ចំនួននាទីដែលកម្មវិធីបានបើក វគ្គចូលមក និងចេញពីកុំព្យូទ័រនេះ ព្រមទាំងចំនួននាទីរបស់វគ្គទាំងនោះ ចំនួនវគ្គដែលឆ្លងកាត់ម៉ាស៊ីនមេរបស់ KOOMPI និងមូលហេតុដែលការតភ្ជាប់បរាជ័យ (ឧទាហរណ៍ ឧបករណ៍ម្ខាងទៀតកំពុងអហ្វឡាញ)",
      "មិនដែលផ្ញើ៖ លេខសម្គាល់ ឬឈ្មោះឧបករណ៍ អាសយដ្ឋាន IP ឈ្មោះឯកសារ សារជជែក ឬអ្វីដែលអ្នកវាយ",
    ],
    usageWhen: (destination) =>
      `ផ្ញើប្រហែលម្ដងក្នុងមួយសប្ដាហ៍ទៅកាន់ ${destination}។ ពេលបិទមុខងារនេះ ស្ថិតិដែលមិនទាន់ផ្ញើនឹងត្រូវលុបចោល។`, // REVIEW: new (usage counts)
    usageNext: "របាយការណ៍បន្ទាប់", // REVIEW: new (usage counts)
    usageNothingYet: "មិនទាន់មានអ្វីរង់ចាំផ្ញើទេ។ ថ្ងៃនីមួយៗត្រូវផ្ញើ បន្ទាប់ពីថ្ងៃនោះកន្លងផុត។", // REVIEW: new (usage counts)
    usageToday: "ថ្ងៃនេះរហូតមកដល់ពេលនេះ (ផ្ញើបន្ទាប់ពីថ្ងៃនេះកន្លងផុត)", // REVIEW: new (usage counts)
    usageOff: "ស្ថិតិប្រើប្រាស់ត្រូវបានបិទ៖ គ្មានអ្វីត្រូវបានរាប់ ឬផ្ញើទេ។", // REVIEW: new (usage counts)
    usageDevBuild: "កំណែសម្រាប់អភិវឌ្ឍន៍នេះ មិនរាប់ និងមិនផ្ញើអ្វីទាំងអស់។", // REVIEW: new (usage counts)
    usageUnavailable: "មិនអាចបង្ហាញរបាយការណ៍នៅពេលនេះបានទេ។", // REVIEW: new (usage counts)
    usageProblems:
      "ការរាយការណ៍បញ្ហាគឺដាច់ដោយឡែក៖ វាផ្ញើតែពេលអ្នកចុច ផ្ញើ ជាមួយរបាយការណ៍ដែលអ្នកឃើញនៅទីនោះ។", // REVIEW: new (problem reports)

    acceptIncoming: "អនុញ្ញាតការភ្ជាប់ចូល",
    acceptIncomingHint: "ពេលបិទ គ្មាននរណាអាចមើល ឬបញ្ជាឧបករណ៍នេះបានទេ។",
    unattended: "ការចូលប្រើពេលគ្មានអ្នកនៅ",
    unattendedHintOn: "បានកំណត់ពាក្យសម្ងាត់ហើយ។ អ្នកដែលដឹងពាក្យសម្ងាត់នេះ អាចភ្ជាប់មកបានដោយមិនចាំបាច់ឱ្យអ្នកចុចយល់ព្រមទេ។",
    unattendedHintOff: "មិនទាន់មានពាក្យសម្ងាត់ទេ។ រាល់ការភ្ជាប់ចូល ត្រូវចុចទទួលយកនៅលើឧបករណ៍នេះ។",
    alwaysAsk: "សុំការយល់ព្រមជានិច្ច",
    alwaysAskHint: "បង្ហាញផ្ទាំងឱ្យចុចទទួលយក ទោះបីគេបញ្ចូលពាក្យសម្ងាត់ត្រឹមត្រូវក៏ដោយ។",
    defaultPermissions: "សិទ្ធិលំនាំដើមសម្រាប់វគ្គភ្ជាប់ចូល",
    clearPassword: "លុបពាក្យសម្ងាត់",
    passwordCleared: "បានបិទការចូលប្រើពេលគ្មានអ្នកនៅ",

    server: "ម៉ាស៊ីនមេតភ្ជាប់",
    serverHint: "host:port ឬអាសយដ្ឋាន wss:// សម្រាប់ម៉ាស៊ីនមេដែលនៅពីក្រោយ HTTPS។ port លំនាំដើមគឺ 47800។",
    serverInvalid: "បញ្ចូលឈ្មោះ host ឬ IP (អាចបន្ថែម :port) ឬអាសយដ្ឋាន wss://",
    serverStatus: "ស្ថានភាព",
    serverApplied: "បានប្ដូរម៉ាស៊ីនមេ — កំពុងភ្ជាប់ឡើងវិញ",

    defaultQuality: "គុណភាពលំនាំដើមសម្រាប់វគ្គថ្មី",

    osPermissionsIntro:
      "ប្រព័ន្ធប្រតិបត្តិការត្រូវអនុញ្ញាតឱ្យ KOOMPI Remote ថតអេក្រង់ ព្រមទាំងបញ្ជាកណ្ដុរ និងក្ដារចុចជាមុនសិន ទើបអ្នកផ្សេងអាចបញ្ជាឧបករណ៍នេះបាន។",
    screenRecording: "ថតអេក្រង់ (Screen Recording)",
    screenRecordingHint: "ចាំបាច់ដើម្បីឱ្យអ្នកផ្សេងមើលឃើញអេក្រង់នេះ។",
    accessibility: "ភាពងាយស្រួល (Accessibility)",
    accessibilityHint: "ចាំបាច់ដើម្បីឱ្យអ្នកផ្សេងប្រើកណ្ដុរ និងក្ដារចុចបាន។",
    linuxSharing: "អេក្រង់ កណ្ដុរ និងក្ដារចុច", // REVIEW: new (Linux)
    linuxSeeOnly: "មើលបានប៉ុណ្ណោះ", // REVIEW: new (Linux)
    linuxChooseAgain: "ជ្រើសរើសម្ដងទៀត", // REVIEW: new (Linux)
    linuxSharingHint:
      "កុំព្យូទ័រនឹងសួរថាត្រូវចែករំលែកអេក្រង់ណា។ សូមអនុញ្ញាតម្ដង ដើម្បីឱ្យអ្នកផ្សេងអាចភ្ជាប់បាន ពេលគ្មាននរណានៅទីនេះ។", // REVIEW: new (Linux)
    granted: "បានអនុញ្ញាត",
    denied: "មិនបានអនុញ្ញាត",
    notDetermined: "មិនទាន់ស្នើសុំ",
    notApplicable: "មិនចាំបាច់",
    openSettings: "បើកការកំណត់",
    refresh: "ពិនិត្យម្ដងទៀត",

    version: "កំណែ",
    deviceId: "លេខសម្គាល់",
    fingerprint: "ស្នាមសម្គាល់កូនសោ",
    fingerprintHint: "ប្រៀបធៀបលេខកូដនេះជាមួយអ្វីដែលម្ខាងទៀតឃើញ ដើម្បីផ្ទៀងផ្ទាត់ការតភ្ជាប់។",
    os: "ប្រព័ន្ធប្រតិបត្តិការ",
    unavailable: "មិនមាន",
    copyFingerprint: "ចម្លងស្នាមសម្គាល់កូនសោ",
    tagline: "កម្មវិធីបញ្ជាកុំព្យូទ័រពីចម្ងាយដោយសុវត្ថិភាព ពី KOOMPI",
    // REVIEW: the author's name is kept in Latin script; use the author's own Khmer spelling if they prefer.
    ornamentCredit: "ក្បាច់ខ្មែរ៖ Suon May Sophanith (suonmaysophanith.com)",
  },

  identity: {
    title: "ការព្រមានសុវត្ថិភាព",
    trust: "ទុកចិត្តកូនសោថ្មី ហើយភ្ជាប់",
    confirmTitle: "ទុកចិត្តកូនសោសុវត្ថិភាពថ្មី?",
    confirmBody: (who) =>
      `សូមបន្តតែក្នុងករណីម្ចាស់ឧបករណ៍ ${who} បញ្ជាក់ថាបានដំឡើង KOOMPI Remote ឡើងវិញ ឬប្ដូរឧបករណ៍ថ្មីប៉ុណ្ណោះ។ បើមិនដូច្នោះទេ អាចមាននរណាម្នាក់កំពុងក្លែងបន្លំជាឧបករណ៍នេះ។`,
    confirm: "ទុកចិត្ត ហើយភ្ជាប់",
  },

  authFailed: {
    title: (who) => `មានការបញ្ចូលពាក្យសម្ងាត់ខុសពី ${who}`,
    attempts: (n) => `ខុស ${n} ដង`,
    locked: (time) => `ការចូលដោយពាក្យសម្ងាត់ត្រូវបានផ្អាករហូតដល់ ${time}`,
  },

  // Report a Problem… (ARCHITECTURE §5.7). Every string below is machine-drafted.
  problems: {
    title: "រាយការណ៍បញ្ហា", // REVIEW: new (problem reports)
    intro: "ប្រាប់ KOOMPI ពីអ្វីដែលមិនប្រក្រតី។ អ្នកអាចអានអ្វីៗទាំងអស់ដែលនឹងផ្ញើ មុនពេលអ្នកផ្ញើ។", // REVIEW: new (problem reports)
    rowLabel: "មានអ្វីមិនដំណើរការមែនទេ?", // REVIEW: new (problem reports)
    rowHint: "ប្រាប់ KOOMPI។ របាយការណ៍ដែលសរសេរពេលគ្មានអ៊ីនធឺណិត នឹងផ្ញើនៅពេលកុំព្យូទ័រនេះមានអ៊ីនធឺណិតវិញ។", // REVIEW: new (problem reports)
    open: "រាយការណ៍បញ្ហា…", // REVIEW: new (problem reports)
    what: "តើមានអ្វីកើតឡើង?", // REVIEW: new (problem reports)
    whatPlaceholder: "ឧទាហរណ៍៖ ក្រោយពេលភ្ជាប់ អេក្រង់ម្ខាងទៀតនៅតែខ្មៅ។", // REVIEW: new (problem reports)
    whatHint: "អ្នកកំពុងធ្វើអ្វី ហើយអ្វីដែលបានកើតឡើងជំនួសវិញ។", // REVIEW: new (problem reports)
    whatRequired: "សូមរៀបរាប់ពីអ្វីដែលបានកើតឡើង។", // REVIEW: new (problem reports)
    whatTooLong: (max) => `វែងពេក៖ យ៉ាងច្រើន ${max} តួអក្សរ។`, // REVIEW: new (problem reports)
    whatTooManyLines: (max) => `វែងពេក៖ យ៉ាងច្រើន ${max} បន្ទាត់។`, // REVIEW: new (problem reports)
    count: (n, max) => `${n} / ${max}`,
    contact: "តើ KOOMPI អាចទាក់ទងអ្នកតាមរបៀបណា?", // REVIEW: new (problem reports)
    contactPlaceholder: "លេខទូរសព្ទ ឬ Telegram", // REVIEW: new (problem reports)
    contactHint: "មិនចាំបាច់ទេ។ ទុកឲ្យនៅទទេ បើអ្នកមិនត្រូវការចម្លើយ។", // REVIEW: new (problem reports)
    contactTooLong: (max) => `វែងពេក៖ យ៉ាងច្រើន ${max} តួអក្សរ។`, // REVIEW: new (problem reports)
    includeId: "ដាក់បញ្ចូលលេខសម្គាល់ Remote របស់ខ្ញុំ", // REVIEW: new (problem reports)
    includeIdHint: (id) => `${id}។ វាជួយ KOOMPI ពិនិត្យមើលការតភ្ជាប់របស់កុំព្យូទ័រនេះ។`, // REVIEW: new (problem reports)
    includeIdPending: "កុំព្យូទ័រនេះមិនទាន់មានលេខសម្គាល់នៅឡើយទេ។", // REVIEW: new (problem reports)
    show: "មើលអ្វីដែលត្រូវផ្ញើ", // REVIEW: new (problem reports), same as usageShow
    sentTo: (destination) => `ផ្ញើទៅកាន់ ${destination} ដូចគ្នាទាំងស្រុងនឹងអ្វីដែលបង្ហាញក្នុង មើលអ្វីដែលត្រូវផ្ញើ។`, // REVIEW: new (problem reports)
    offline:
      "គ្មានអ៊ីនធឺណិតមែនទេ? របាយការណ៍នឹងរង់ចាំនៅលើកុំព្យូទ័រនេះ ហើយផ្ញើនៅពេលមានអ៊ីនធឺណិតវិញ (រហូតដល់ 30 ថ្ងៃ)។", // REVIEW: new (problem reports)
    devBuild: "កំណែសម្រាប់អភិវឌ្ឍន៍នេះមិនផ្ញើរបាយការណ៍ទេ៖ ការចុច ផ្ញើ នឹងរក្សាទុករបាយការណ៍នៅលើកុំព្យូទ័រនេះ។", // REVIEW: new (problem reports)
    waiting: (n) => `មានរបាយការណ៍មុនៗ ${n} កំពុងរង់ចាំផ្ញើ។`, // REVIEW: new (problem reports)
    previewUnavailable: "មិនអាចបង្ហាញរបាយការណ៍នៅពេលនេះបានទេ។", // REVIEW: new (problem reports), same as usageUnavailable
    send: "ផ្ញើ", // REVIEW: new (problem reports)
    sent: "បានផ្ញើរបាយការណ៍", // REVIEW: new (problem reports)
    sentHint: "សូមអរគុណ។ KOOMPI បានទទួលហើយ។", // REVIEW: new (problem reports)
    queued: "បានរក្សាទុករបាយការណ៍", // REVIEW: new (problem reports)
    queuedHint: "វានឹងត្រូវផ្ញើនៅពេលកុំព្យូទ័រនេះមានអ៊ីនធឺណិត។", // REVIEW: new (problem reports)
    queuedDevBuild: "កំណែសម្រាប់អភិវឌ្ឍន៍នេះមិនផ្ញើរបាយការណ៍ទេ។", // REVIEW: new (problem reports)
    failed: "មិនអាចផ្ញើរបាយការណ៍បានទេ", // REVIEW: new (problem reports)
  },

  passwordDialog: {
    title: "ពាក្យសម្ងាត់សម្រាប់ចូលប្រើពេលគ្មានអ្នកនៅ",
    body: "អ្នកដែលដឹងពាក្យសម្ងាត់នេះ អាចភ្ជាប់មកឧបករណ៍នេះបាន ដោយមិនចាំបាច់ឱ្យអ្នកចុចទទួលយករាល់ពេលទេ។",
    password: "ពាក្យសម្ងាត់ថ្មី",
    confirm: "បញ្ជាក់ពាក្យសម្ងាត់",
    tooShort: "ប្រើយ៉ាងហោចណាស់ 8 តួអក្សរ",
    mismatch: "ពាក្យសម្ងាត់មិនដូចគ្នាទេ",
    save: "រក្សាទុកពាក្យសម្ងាត់",
    saved: "បានរក្សាទុកពាក្យសម្ងាត់",
  },

  reasons: {
    password_required: "ឧបករណ៍នេះត្រូវការពាក្យសម្ងាត់។",
    wrong_password: "ពាក្យសម្ងាត់មិនត្រឹមត្រូវ។",
    too_many_attempts: "បញ្ចូលពាក្យសម្ងាត់ខុសច្រើនដងពេក។ សូមរង់ចាំមួយសន្ទុះ រួចសាកល្បងម្ដងទៀត។",
    declined: "អ្នកប្រើម្ខាងទៀតបានបដិសេធការតភ្ជាប់។",
    accept_timeout: "គ្មាននរណាឆ្លើយតបសំណើទាន់ពេលទេ។",
    incoming_disabled: "ឧបករណ៍ម្ខាងទៀតមិនទទួលការតភ្ជាប់នៅពេលនេះទេ។",
    peer_offline: "ឧបករណ៍ម្ខាងទៀតកំពុងអហ្វឡាញ។",
    peer_not_found: "គ្មានឧបករណ៍ណាមានលេខសម្គាល់នេះទេ។ សូមពិនិត្យលេខឡើងវិញ។",
    self_connect: "នេះជាលេខសម្គាល់របស់ឧបករណ៍នេះផ្ទាល់។",
    rate_limited: "សាកល្បងច្រើនដងពេក។ សូមរង់ចាំមួយនាទី រួចសាកល្បងម្ដងទៀត។",
    server_busy: "ម៉ាស៊ីនមេកំពុងរវល់។ សូមរង់ចាំបន្តិច រួចសាកល្បងម្ដងទៀត។",
    server_unreachable: "មិនអាចភ្ជាប់ទៅម៉ាស៊ីនមេតភ្ជាប់បានទេ។ សូមពិនិត្យការតភ្ជាប់អ៊ីនធឺណិតរបស់អ្នក។",
    identity_mismatch:
      "កូនសោអត្តសញ្ញាណរបស់ឧបករណ៍ម្ខាងទៀតបានផ្លាស់ប្ដូរ។ ការតភ្ជាប់ត្រូវបានបញ្ឈប់ ដើម្បីការពារសុវត្ថិភាពរបស់អ្នក។",
    identity_changed:
      "កូនសោសុវត្ថិភាពរបស់ឧបករណ៍នេះបានផ្លាស់ប្ដូរ ចាប់តាំងពីអ្នកភ្ជាប់លើកមុន។ អាចមាននរណាម្នាក់កំពុងក្លែងបន្លំជាឧបករណ៍នេះ។",
    auth_timeout: "អ្នកមិនបានបញ្ចូលពាក្យសម្ងាត់ទាន់ពេលទេ។",
    handshake_timeout: "មិនអាចបង្កើតការតភ្ជាប់សុវត្ថិភាពបានទាន់ពេលទេ។",
    network_error: "ការតភ្ជាប់ត្រូវបានរំខានដោយសារបញ្ហាបណ្ដាញ។",
    connection_lost: "ការតភ្ជាប់បានដាច់៖ ឧបករណ៍ម្ខាងទៀតឈប់ឆ្លើយតប។",
    timed_out: "ការតភ្ជាប់បានអស់ពេលកំណត់។",
    protocol_error: "ឧបករណ៍ម្ខាងទៀតបានផ្ញើទិន្នន័យដែលកម្មវិធីកំណែនេះមិនស្គាល់។ សូមធ្វើបច្ចុប្បន្នភាពកម្មវិធីនៅឧបករណ៍ទាំងពីរ។",
    ended_by_me: "អ្នកបានបញ្ចប់វគ្គ។",
    ended_by_peer: "ម្ខាងទៀតបានបញ្ចប់វគ្គ។",
    declined_by_me: "អ្នកបានបដិសេធសំណើ។",
    viewer_cancelled: "សំណើត្រូវបានដកវិញ។",
    viewer_left: "អ្នកចូលមើលបានចាកចេញពីវគ្គ។",
    capture_failed: "មិនអាចថតអេក្រង់របស់ឧបករណ៍នេះបានទេ។",
    other: "មានបញ្ហាកើតឡើង។",
  },
  // Khmer has no plural forms; the count reads the same for 1 and many.
  wrongPasswordLeft: (n) => `ពាក្យសម្ងាត់មិនត្រឹមត្រូវ។ នៅសល់ ${n} ដងទៀត។`,

  errors: {
    generic: "មានបញ្ហាកើតឡើង",
    connectFailed: "មិនអាចចាប់ផ្ដើមការតភ្ជាប់បានទេ",
    selfConnect: "នេះជាលេខសម្គាល់របស់ឧបករណ៍នេះផ្ទាល់",
    loadFailed: "មិនអាចទាញទិន្នន័យបានទេ",
    fullscreenFailed: "មិនអាចប្រើពេញអេក្រង់បានទេ",
    failed: {
      disconnect: "មិនអាចផ្ដាច់ការតភ្ជាប់បានទេ",
      sendPassword: "មិនអាចផ្ញើពាក្យសម្ងាត់បានទេ",
      switchDisplay: "មិនអាចប្ដូរអេក្រង់បានទេ",
      changeQuality: "មិនអាចប្ដូរគុណភាពបានទេ",
      clipboardSync: "មិនអាចប្ដូរសមកាលកម្មក្ដារតម្បៀតខ្ទាស់បានទេ",
      sendClipboard: "មិនអាចផ្ញើអត្ថបទក្ដារតម្បៀតខ្ទាស់បានទេ",
      sendChat: "មិនអាចផ្ញើសារបានទេ",
      accept: "មិនអាចទទួលយកសំណើបានទេ",
      updatePermissions: "មិនអាចប្ដូរសិទ្ធិបានទេ",
      endSession: "មិនអាចបញ្ចប់វគ្គបានទេ",
      save: "មិនអាចរក្សាទុកបានទេ",
      savePassword: "មិនអាចរក្សាទុកពាក្យសម្ងាត់បានទេ",
      openSettings: "មិនអាចបើក System Settings បានទេ",
      adminAlways: "មិនអាចប្ដូររបៀបបើក KOOMPI Remote បានទេ", // REVIEW: new (administrator apps)
      restartAsAdmin: "មិនអាចចាប់ផ្ដើមឡើងវិញជា administrator បានទេ", // REVIEW: new (administrator apps)
      remove: "មិនអាចដកចេញបានទេ",
      delete: "មិនអាចលុបបានទេ",
      copy: "មិនអាចចម្លងបានទេ",
      forgetKey: "មិនអាចប្ដូរកូនសោសុវត្ថិភាពបានទេ",
      sendFiles: "មិនអាចផ្ញើឯកសារបានទេ", // REVIEW: new (file transfer)
      cancelTransfer: "មិនអាចបោះបង់បានទេ", // REVIEW: new (file transfer)
      showInFolder: "មិនអាចបង្ហាញឯកសារបានទេ", // REVIEW: new (file transfer)
    },
  },

  // The macOS menu bar. "KOOMPI Remote" stays in Latin script.
  menu: {
    about: "អំពី KOOMPI Remote",
    settings: "ការកំណត់…",
    services: "សេវាកម្ម",
    hide: "លាក់ KOOMPI Remote",
    hideOthers: "លាក់កម្មវិធីផ្សេងទៀត",
    showAll: "បង្ហាញទាំងអស់",
    quit: "ចាកចេញពី KOOMPI Remote",
    file: "ឯកសារ",
    connect: "ភ្ជាប់ទៅលេខសម្គាល់…",
    addDevice: "បន្ថែមឧបករណ៍…",
    closeWindow: "បិទបង្អួច",
    edit: "កែសម្រួល",
    undo: "មិនធ្វើវិញ",
    redo: "ធ្វើវិញ",
    cut: "កាត់",
    copy: "ចម្លង",
    paste: "បិទភ្ជាប់",
    selectAll: "ជ្រើសទាំងអស់",
    view: "ទិដ្ឋភាព",
    home: "ទំព័រដើម",
    previousTab: "បង្ហាញផ្ទាំងមុន",
    nextTab: "បង្ហាញផ្ទាំងបន្ទាប់",
    fullScreen: "ពេញអេក្រង់",
    session: "វគ្គ",
    screen: "អេក្រង់ និងគុណភាព…",
    keyboard: "ក្ដារចុច និងក្ដារតម្បៀតខ្ទាស់…",
    files: "ឯកសារ…", // REVIEW: new (file transfer)
    chat: "បង្ហាញការជជែក",
    releaseKeyboard: "បញ្ឈប់ការផ្ញើក្ដារចុច",
    endSession: "បញ្ចប់វគ្គ",
    window: "បង្អួច",
    minimize: "បង្រួម",
    zoom: "ពង្រីក",
    bringAllToFront: "នាំបង្អួចទាំងអស់មកខាងមុខ",
    help: "ជំនួយ",
    reportProblem: "រាយការណ៍បញ្ហា…",
    products: "ផលិតផល KOOMPI",
  },

  dev: {
    menu: "ប្រព័ន្ធសាកល្បង (Mock)",
    badge: "Mock",
    incoming: "សាកល្បងសំណើភ្ជាប់ចូល",
    authFailed: "សាកល្បងការបញ្ចូលពាក្យសម្ងាត់ខុស",
    incomingWithdrawn: "សំណើភ្ជាប់ចូលដែលត្រូវបានដកវិញ",
    peerChat: "ម្ខាងទៀតផ្ញើសារ",
    peerFile: "ម្ខាងទៀតផ្ញើឯកសារ", // REVIEW: new (dev menu)
    peerFileFails: "ម្ខាងទៀតផ្ញើឯកសារដែលបរាជ័យ", // REVIEW: new (dev menu)
    failTransfer: "ការផ្ទេរដែលកំពុងដំណើរការបរាជ័យ (ថាសពេញ)", // REVIEW: new (dev menu)
    peerFilesOff: "ម្ខាងទៀតបិទការផ្ទេរឯកសារ", // REVIEW: new (dev menu)
    peerFilesOn: "ម្ខាងទៀតបើកការផ្ទេរឯកសារ", // REVIEW: new (dev menu)
    dragFiles: "អូសឯកសារ 2 មកលើអេក្រង់", // REVIEW: new (dev menu)
    updates: "ការធ្វើបច្ចុប្បន្នភាព", // REVIEW: new (updates)
    updateAvailable: "មានកំណែថ្មីជាងនេះ", // REVIEW: new (updates)
    updateUpToDate: "គ្មានកំណែថ្មី (ថ្មីបំផុតហើយ)", // REVIEW: new (updates)
    updateOffline: "ការពិនិត្យរកកំណែថ្មីបរាជ័យ៖ អហ្វឡាញ", // REVIEW: new (updates)
    updateBadSignature: "ការធ្វើបច្ចុប្បន្នភាពបរាជ័យ៖ ហត្ថលេខាមិនត្រឹមត្រូវ", // REVIEW: new (updates)
    updateFailed: "ការធ្វើបច្ចុប្បន្នភាពបរាជ័យ៖ បញ្ហាផ្សេងទៀត", // REVIEW: new (updates)
    toggleNetwork: "បិទ ឬបើកបណ្ដាញ",
    resetPermissions: "កំណត់សិទ្ធិប្រព័ន្ធឡើងវិញ",
    reset: "លុបទិន្នន័យសាកល្បង",
    scenarios: "លេខសម្គាល់សាកល្បង",
    scenarioFail: "999 999 999 — ឧបករណ៍អហ្វឡាញ",
    scenarioPassword: "222 222 222 — ពាក្យសម្ងាត់ “koompi”",
    scenarioReject: "333 333 333 — បដិសេធសំណើ",
    scenarioDrop: "444 444 444 — ដាច់ក្រោយ 20 វិនាទី",
    scenarioViewOnly: "555 555 555 — មើលតែប៉ុណ្ណោះ",
    scenarioIdentity: "666 666 666 — កូនសោសុវត្ថិភាពបានប្ដូរ",
  },
};
