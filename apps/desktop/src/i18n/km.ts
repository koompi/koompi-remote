/*
 * Khmer UI strings — machine-drafted; needs native-speaker review before release.
 * Lines marked `// REVIEW:` are the translations we are least sure of.
 *
 * Glossary (keep these consistent everywhere):
 *   address / ID (9-digit number) ... លេខសម្គាល់
 *   address book .................... បញ្ជីឧបករណ៍
 *   session ......................... វគ្គ
 *   connection / connect ............ ការតភ្ជាប់ / ភ្ជាប់
 *   password ........................ ពាក្យសម្ងាត់
 *   unattended access ............... ការចូលប្រើគ្មានអ្នកចាំ
 *   rendezvous server ............... ម៉ាស៊ីនមេតភ្ជាប់
 *   device / remote device .......... ឧបករណ៍ / ឧបករណ៍ពីចម្ងាយ
 *   the other side (peer) ........... ម្ខាងទៀត
 *   clipboard ....................... ក្ដារតម្បៀតខ្ទាស់
 *   permission ...................... សិទ្ធិ
 *   accept / dismiss (decline) ...... ទទួលយក / បដិសេធ
 *   (identity) key / fingerprint .... កូនសោ / ស្នាមសម្គាល់កូនសោ
 *
 * "KOOMPI Remote", macOS pane names (System Settings, Screen Recording,
 * Accessibility) and key names (Ctrl, Enter…) stay in Latin script: that is
 * what users see on their keyboards and in the untranslated macOS UI.
 * Peer IDs, fps/kbps, ms and other technical numbers stay in Latin digits.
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
    edit: "កែ",
    copy: "ចម្លង",
    copied: "បានចម្លងទៅក្ដារតម្បៀតខ្ទាស់",
    connect: "ភ្ជាប់",
    retry: "ព្យាយាមម្ដងទៀត",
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
    // REVIEW: "Get help" — literally "receive help".
    getHelp: "ទទួលជំនួយ",
    // REVIEW:
    getHelpHint: "សូមអានលេខសម្គាល់នេះប្រាប់អ្នកដែលជួយអ្នក។",
    // REVIEW: "Help someone" — literally "help another person".
    helpSomeone: "ជួយអ្នកផ្សេង",
    // REVIEW:
    yourDevices: "ឧបករណ៍របស់អ្នក",
    yourId: "លេខសម្គាល់របស់អ្នក",
    // REVIEW:
    idPending: "កំពុងយកលេខសម្គាល់របស់អ្នក…",
    // REVIEW:
    idOffline: "លេខសម្គាល់របស់អ្នកនឹងបង្ហាញ ពេលអ្នកអនឡាញ",
    copyId: "ចម្លងលេខសម្គាល់",
    // REVIEW: "unattended access" — literally "access with nobody waiting (at the device)".
    unattended: "ការចូលប្រើគ្មានអ្នកចាំ",
    // REVIEW:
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
    suggestions: "ការណែនាំ",
    favourites: "ចំណូលចិត្ត",
    fromAddressBook: "បញ្ជីឧបករណ៍",
    fromRecent: "ថ្មីៗ",

    recent: "ថ្មីៗ",
    addressBook: "បញ្ជីឧបករណ៍",
    // REVIEW:
    recentEmptyTitle: "មិនទាន់មានការតភ្ជាប់ថ្មីៗទេ",
    // REVIEW:
    recentEmpty: "កុំព្យូទ័រដែលអ្នកភ្ជាប់ នឹងបង្ហាញនៅទីនេះ។",
  },

  koompiApps: {
    // REVIEW: "More from KOOMPI"
    title: "កម្មវិធីផ្សេងទៀតពី KOOMPI",
    // REVIEW: "Planned"
    planned: "គ្រោងនឹងមាន",
    // REVIEW: "Previous"
    previous: "មុន",
    // REVIEW: "Next"
    next: "បន្ទាប់",
    // REVIEW: "Hide"
    hide: "លាក់",
    // REVIEW: "Hidden from Home. Turn it back on in Settings › General."
    hidden: "បានលាក់ពីទំព័រដើម។ បើកវាវិញបាននៅ ការកំណត់ › ទូទៅ។",
    // REVIEW: "{name}: {tagline}. [Planned.] Opens in your browser."
    itemLabel: (name, tagline, planned) =>
      `${name}៖ ${tagline}។${planned ? " គ្រោងនឹងមាន។" : ""} បើកក្នុងកម្មវិធីរុករករបស់អ្នក។`,
  },

  products: {
    // REVIEW: "See all"
    seeAll: "មើលទាំងអស់",
    // REVIEW: "See all KOOMPI products"
    seeAllLabel: "មើលទាំងអស់ ផលិតផល KOOMPI",
    // REVIEW: "See KOOMPI products"
    seeAllProducts: "មើលផលិតផល KOOMPI",
    back: "ទំព័រដើម",
    // REVIEW: "Back to Home"
    backLabel: "ត្រឡប់ទៅទំព័រដើម",
    // REVIEW: "KOOMPI products"
    title: "ផលិតផល KOOMPI",
    // REVIEW: "Software, school computer labs and computers from KOOMPI, a technology company in Cambodia."
    lead: "កម្មវិធី បន្ទប់កុំព្យូទ័រសម្រាប់សាលារៀន និងកុំព្យូទ័រ ពី KOOMPI ក្រុមហ៊ុនបច្ចេកវិទ្យានៅកម្ពុជា។",
    software: "កម្មវិធី",
    // REVIEW: "For schools"
    schools: "សម្រាប់សាលារៀន",
    computers: "កុំព្យូទ័រ",
    // REVIEW: "From $470"
    from: (usd) => `ចាប់ពី $${usd}`,
    // REVIEW: "From $470 per Ministation"
    perMinistation: (usd) => `ចាប់ពី $${usd} ក្នុងមួយ Ministation`,
    // REVIEW: "Starting prices in US dollars, as koompi.com listed them in December 2026. The website has today's prices."
    pricesNote: "តម្លៃចាប់ផ្ដើមជាដុល្លារអាមេរិក តាមគេហទំព័រ koompi.com ក្នុងខែធ្នូ ឆ្នាំ 2026។ តម្លៃថ្ងៃនេះមាននៅលើគេហទំព័រ។",
    // REVIEW: "Get an estimate"
    estimate: "ប៉ាន់ស្មានតម្លៃ",
    // REVIEW: "Visit koompi.com"
    visitSite: "ចូលមើល koompi.com",
    cardLabel: (name, price, host) => `${name}${price ? ` ${price}` : ""}។ បើក ${host} ក្នុងកម្មវិធីរុករករបស់អ្នក។`,
    items: {
      lab: {
        // REVIEW: "A teacher console for school computer labs. See every student screen, lock the room and open websites in one click. Works offline on the school network, in Khmer and English."
        description:
          "កម្មវិធីសម្រាប់គ្រូ ដើម្បីគ្រប់គ្រងបន្ទប់កុំព្យូទ័ររបស់សាលា។ មើលអេក្រង់សិស្សទាំងអស់ ចាក់សោបន្ទប់ និងបើកគេហទំព័រ ដោយចុចតែម្ដង។ ដំណើរការលើបណ្ដាញសាលាដោយគ្មានអ៊ីនធឺណិត ជាភាសាខ្មែរ និងអង់គ្លេស។",
        // REVIEW: "Free for up to 5 PCs", "Windows, macOS and Linux"
        facts: ["ឥតគិតថ្លៃ រហូតដល់ 5 គ្រឿង", "Windows, macOS និង Linux"],
      },
      os: {
        // REVIEW: "KOOMPI's open, Linux-based operating system, with immutable and mutable modes, smart updates and an app store."
        description:
          "ប្រព័ន្ធប្រតិបត្តិការបើកចំហរបស់ KOOMPI ដែលផ្អែកលើ Linux មានរបៀបមិនអាចកែប្រែ និងអាចកែប្រែបាន ការអាប់ដេតឆ្លាតវៃ និងហាងកម្មវិធី។",
        // REVIEW: "Beta", "Free to download"
        facts: ["បេតា", "ទាញយកឥតគិតថ្លៃ"],
      },
      cloud: {
        // REVIEW: "Apps, databases and servers, hosted for you by KOOMPI."
        description: "កម្មវិធី មូលដ្ឋានទិន្នន័យ និងម៉ាស៊ីនមេ ដែល KOOMPI បង្ហោះជូនអ្នក។",
        facts: [],
      },
      onelab: {
        // REVIEW: "A complete computer lab for your school: KOOMPI Ministations, an offline content server, Wi-Fi, KOOMPI Lab and a free ICT curriculum, set up by the KOOMPI team."
        description:
          "បន្ទប់កុំព្យូទ័រពេញលេញសម្រាប់សាលារបស់អ្នក៖ KOOMPI Ministation ម៉ាស៊ីនមេមាតិកាដែលប្រើបានដោយគ្មានអ៊ីនធឺណិត Wi-Fi, KOOMPI Lab និងកម្មវិធីសិក្សា ICT ឥតគិតថ្លៃ ដំឡើងដោយក្រុមការងារ KOOMPI។",
        // REVIEW: "Installed in Phnom Penh and the provinces"
        facts: ["ដំឡើងនៅភ្នំពេញ និងតាមខេត្ត"],
      },
      ministation: {
        // REVIEW: "A 24-inch all-in-one computer for offices, classrooms and home."
        description: "កុំព្យូទ័រគ្រប់មុខងារក្នុងមួយ (all-in-one) ទំហំ 24 អ៊ីញ សម្រាប់ការិយាល័យ ថ្នាក់រៀន និងផ្ទះ។",
        // REVIEW: "16 GB memory"
        facts: ["Intel N150", "អង្គចងចាំ 16 GB", "256 GB SSD"],
      },
      miniv2: {
        // REVIEW: "The second-generation KOOMPI Mini, a small PC in a 115 mm box."
        description: "KOOMPI Mini ជំនាន់ទីពីរ កុំព្យូទ័រតូចក្នុងប្រអប់ទំហំ 115 មីលីម៉ែត្រ។",
        facts: ["Intel N150", "អង្គចងចាំ 16 GB", "256 GB SSD"],
      },
      monitor: {
        // REVIEW: "A 24-inch IPS display at 1080p, for more documents and projects on screen at once."
        description: "អេក្រង់ IPS ទំហំ 24 អ៊ីញ គុណភាព 1080p សម្រាប់បើកឯកសារ និងគម្រោងច្រើនលើអេក្រង់ក្នុងពេលតែមួយ។",
        facts: [],
      },
    },
  },

  recent: {
    actions: (name) => `សកម្មភាពសម្រាប់ ${name}`,
    addToAddressBook: "បន្ថែមទៅបញ្ជីឧបករណ៍",
    inAddressBook: "មានក្នុងបញ្ជីឧបករណ៍ហើយ",
    remove: "ដកចេញពីថ្មីៗ",
    removed: "បានដកចេញពីវគ្គថ្មីៗ",
    noPreview: "គ្មានរូបមើលជាមុន",
    // REVIEW:
    inSession: "បានភ្ជាប់",
  },

  contacts: {
    search: "ស្វែងរកក្នុងបញ្ជីឧបករណ៍",
    searchPlaceholder: "ស្វែងរកតាមឈ្មោះ លេខសម្គាល់ ឬស្លាក",
    filter: "តម្រង",
    all: "ទាំងអស់",
    favourites: "ចំណូលចិត្ត",
    add: "បន្ថែមឧបករណ៍",
    empty: "បញ្ជីឧបករណ៍របស់អ្នកនៅទទេ",
    emptyHint: "រក្សាទុកឧបករណ៍ដែលអ្នកភ្ជាប់ញឹកញាប់ ជាមួយឈ្មោះ និងស្លាក។",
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
    deleteConfirmBody: (name) => `${name} នឹងត្រូវដកចេញពីបញ្ជីឧបករណ៍របស់អ្នក។ វគ្គថ្មីៗនៅតែរក្សាទុក។`,
    deleted: "បានដកឧបករណ៍ចេញ",
    editTitle: "កែឧបករណ៍",
    addTitle: "បន្ថែមឧបករណ៍",
    alias: "ឈ្មោះ",
    aliasPlaceholder: "ឧ. iMac ការិយាល័យ",
    address: "លេខសម្គាល់",
    tags: "ស្លាក",
    tagsPlaceholder: "វាយស្លាក រួចចុច Enter",
    tagsHint: "ប្រើស្លាកដូចជា ការិយាល័យ គ្រួសារ ឬបន្ទប់ពិសោធន៍ ដើម្បីដាក់ឧបករណ៍ជាក្រុម។",
    removeTag: "ដកស្លាកចេញ",
    markFavourite: "បង្ហាញក្នុងចំណូលចិត្ត",
    duplicate: "លេខសម្គាល់នេះមានក្នុងបញ្ជីឧបករណ៍រួចហើយ",
    saved: "បានធ្វើបច្ចុប្បន្នភាពបញ្ជីឧបករណ៍",
  },

  notices: {
    // REVIEW:
    offlineTitle: "មិនអាចទាក់ទងម៉ាស៊ីនមេ KOOMPI បានទេ",
    // REVIEW:
    offlineBody: "សូមពិនិត្យអ៊ីនធឺណិតរបស់អ្នក ឬអាសយដ្ឋានម៉ាស៊ីនមេនៅក្នុងការកំណត់។",
    retry: "ព្យាយាមម្ដងទៀត",
    // REVIEW:
    permissionsTitle: "អនុញ្ញាតការចែករំលែកអេក្រង់លើ Mac នេះ",
    // REVIEW:
    permissionsBody: (names) => `សូមបើក ${names}។`,
    and: " និង ",
    openSettings: "បើក System Settings",
    screenRecording: "Screen Recording",
    accessibility: "Accessibility",
    later: "ពេលក្រោយ",
  },

  session: {
    connectingTitle: "កំពុងភ្ជាប់",
    connectingTo: (who) => `កំពុងបង្កើតការតភ្ជាប់ដែលបានអ៊ិនគ្រីបទៅ ${who}…`,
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
    // REVIEW: "Hold Esc to leave the remote screen for the session controls."
    releaseHint: "ចុច Esc ឱ្យជាប់ ដើម្បីចេញពីអេក្រង់ម្ខាងទៀត ទៅកាន់ការបញ្ជាវគ្គ។",
    viewOnly: "មើលតែប៉ុណ្ណោះ",
    viewOnlyHint: "អ្នកប្រើម្ខាងទៀតមិនបានអនុញ្ញាតឱ្យបញ្ជាកណ្ដុរ និងក្ដារចុចទេ។",
    encrypted: "អ៊ិនគ្រីបពីចុងដល់ចុង",
    securityInfo: "សុវត្ថិភាពការតភ្ជាប់",
    fingerprintTitle: "កូនសោសុវត្ថិភាពរបស់ឧបករណ៍ម្ខាងទៀត",
    fingerprintHint: "ដើម្បីប្រាកដថាគ្មាននរណាលួចស្ទាក់ សូមពិនិត្យថាម្ខាងទៀតឃើញលេខកូដដូចគ្នា ក្នុង ការកំណត់ › អំពី។",
    fingerprintPending: "មិនទាន់ផ្ទៀងផ្ទាត់",
    endedToast: (who) => `វគ្គជាមួយ ${who} បានបញ្ចប់`,
    failedToast: (who) => `មិនអាចភ្ជាប់ទៅ ${who} បានទេ`,

    passwordTitle: "ត្រូវការពាក្យសម្ងាត់",
    passwordBody: (who) => `${who} ត្រូវបានការពារដោយពាក្យសម្ងាត់។ បញ្ចូលវាដើម្បីភ្ជាប់។`,
    passwordLabel: "ពាក្យសម្ងាត់",
    passwordSubmit: "ដោះសោ",
    passwordAskInstead: "បោះបង់",
  },

  toolbar: {
    label: "ការបញ្ជាវគ្គ",
    // REVIEW:
    screenQuality: "អេក្រង់ និងគុណភាព",
    // REVIEW: short dock label (first word of screenQuality)
    screen: "អេក្រង់",
    // REVIEW:
    keyboardClipboard: "ក្ដារចុច និងក្ដារតម្បៀតខ្ទាស់",
    // REVIEW: short dock label (first word of keyboardClipboard)
    keyboard: "ក្ដារចុច",
    // REVIEW:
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
    actualHint: "ទំហំពិត (មួយភីកសែលពីចម្ងាយ ស្មើមួយភីកសែលអេក្រង់)",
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
    sendClipboardHint: "បិទភ្ជាប់ទៅក្ដារតម្បៀតខ្ទាស់ម្ខាងទៀត",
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
    title: (name) => `${name} ចង់ភ្ជាប់មក`,
    subtitle: (id, os) => `${id} · ${os}`,
    permissionsTitle: "អនុញ្ញាតឱ្យវគ្គនេះ",
    view: "មើលអេក្រង់",
    viewHint: "រួមបញ្ចូលជានិច្ច",
    control: "បញ្ជាកណ្ដុរ និងក្ដារចុច",
    clipboard: "ប្រើក្ដារតម្បៀតខ្ទាស់",
    files: "ផ្ទេរឯកសារ",
    filesHint: "មិនទាន់មាននៅឡើយ",
    notRequested: "មិនបានស្នើ",
    accept: "ទទួលយក",
    dismiss: "បដិសេធ",
    countdown: (s) => `បដិសេធដោយស្វ័យប្រវត្តិក្នុង ${s} វិនាទី`,
    timeLeft: "ពេលនៅសល់ដើម្បីឆ្លើយ",
    cancelled: "សំណើភ្ជាប់ត្រូវបានដកវិញ ឬផុតពេល",
    queued: (n) => `មាន ${n} ទៀតកំពុងរង់ចាំ`,
  },

  hostBanner: {
    regionLabel: "វគ្គដែលកំពុងបញ្ជាឧបករណ៍នេះ",
    title: (who) => `${who} កំពុងភ្ជាប់មកឧបករណ៍នេះ`,
    since: (time) => `ចាប់ពី ${time}`,
    control: "បញ្ជា",
    clipboard: "ក្ដារតម្បៀតខ្ទាស់",
    end: "បញ្ចប់វគ្គ",
    ended: (who) => `វគ្គជាមួយ ${who} បានបញ្ចប់`,
  },

  settings: {
    title: "ការកំណត់",
    tabsLabel: "ផ្នែកការកំណត់",
    general: "ទូទៅ",
    security: "សុវត្ថិភាព",
    network: "បណ្ដាញ",
    display: "ការបង្ហាញ",
    permissions: "សិទ្ធិ",
    about: "អំពី",

    deviceName: "ឈ្មោះឧបករណ៍",
    deviceNameHint: "បង្ហាញដល់អ្នកដែលភ្ជាប់មកឧបករណ៍នេះ។",
    theme: "រូបរាង",
    themeSystem: "តាមប្រព័ន្ធ",
    themeLight: "ភ្លឺ",
    themeDark: "ងងឹត",
    language: "ភាសា",
    // REVIEW: "Show More from KOOMPI on Home"
    showKoompiApps: "បង្ហាញ កម្មវិធីផ្សេងទៀតពី KOOMPI នៅលើទំព័រដើម",
    // REVIEW: "Links to other KOOMPI software. The list may be refreshed from koompi.com once a day."
    showKoompiAppsHint: "តំណទៅកាន់កម្មវិធីផ្សេងទៀតរបស់ KOOMPI។ បញ្ជីនេះអាចធ្វើបច្ចុប្បន្នភាពពី koompi.com ម្ដងក្នុងមួយថ្ងៃ។",

    acceptIncoming: "អនុញ្ញាតការភ្ជាប់ចូល",
    acceptIncomingHint: "ពេលបិទ គ្មាននរណាអាចមើល ឬបញ្ជាឧបករណ៍នេះបានទេ។",
    unattended: "ការចូលប្រើគ្មានអ្នកចាំ",
    unattendedHintOn: "មានពាក្យសម្ងាត់។ អ្នកដែលដឹងវា អាចភ្ជាប់បានដោយមិនចាំបាច់ឱ្យអ្នកយល់ព្រម។",
    unattendedHintOff: "គ្មានពាក្យសម្ងាត់។ ការភ្ជាប់នីមួយៗត្រូវទទួលយកនៅលើឧបករណ៍នេះ។",
    alwaysAsk: "សួរការយល់ព្រមជានិច្ច",
    alwaysAskHint: "បង្ហាញសំណើឱ្យទទួលយក ទោះបីពាក្យសម្ងាត់ត្រឹមត្រូវក៏ដោយ។",
    defaultPermissions: "សិទ្ធិលំនាំដើមសម្រាប់វគ្គភ្ជាប់ចូល",
    clearPassword: "លុបពាក្យសម្ងាត់",
    passwordCleared: "បានបិទការចូលប្រើគ្មានអ្នកចាំ",

    // REVIEW: "rendezvous server" — literally "connection server".
    server: "ម៉ាស៊ីនមេតភ្ជាប់",
    // REVIEW: wss:// hint
    serverHint: "host:port ឬអាសយដ្ឋាន wss:// សម្រាប់ម៉ាស៊ីនមេនៅពីក្រោយ HTTPS — port លំនាំដើមគឺ 47800។",
    // REVIEW: wss:// error
    serverInvalid: "បញ្ចូលឈ្មោះម៉ាស៊ីន ឬ IP (អាចបន្ថែម :port) ឬអាសយដ្ឋាន wss://",
    serverStatus: "ស្ថានភាព",
    serverApplied: "បានប្ដូរម៉ាស៊ីនមេ — កំពុងភ្ជាប់ឡើងវិញ",

    defaultQuality: "គុណភាពលំនាំដើមសម្រាប់វគ្គថ្មី",

    osPermissionsIntro:
      "ប្រព័ន្ធប្រតិបត្តិការត្រូវអនុញ្ញាតឱ្យ KOOMPI Remote ថតអេក្រង់ និងបញ្ជាកណ្ដុរ ក្ដារចុច ទើបអ្នកផ្សេងអាចបញ្ជាឧបករណ៍នេះបាន។",
    screenRecording: "ថតអេក្រង់ (Screen Recording)",
    screenRecordingHint: "ត្រូវការ ដើម្បីឱ្យអ្នកផ្សេងមើលឃើញអេក្រង់នេះ។",
    accessibility: "ភាពងាយស្រួល (Accessibility)",
    accessibilityHint: "ត្រូវការ ដើម្បីឱ្យអ្នកផ្សេងប្រើកណ្ដុរ និងក្ដារចុចបាន។",
    granted: "បានអនុញ្ញាត",
    denied: "មិនបានអនុញ្ញាត",
    notDetermined: "មិនទាន់ស្នើ",
    notApplicable: "មិនត្រូវការ",
    openSettings: "បើកការកំណត់",
    refresh: "ពិនិត្យម្ដងទៀត",

    version: "កំណែ",
    deviceId: "លេខសម្គាល់",
    // REVIEW: "key fingerprint" — literally "identifying mark of the key".
    fingerprint: "ស្នាមសម្គាល់កូនសោ",
    fingerprintHint: "ប្រៀបធៀបវាជាមួយអ្វីដែលម្ខាងទៀតឃើញ ដើម្បីផ្ទៀងផ្ទាត់ការតភ្ជាប់។",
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
      `បន្តតែក្នុងករណីម្ចាស់ ${who} បញ្ជាក់ថាគាត់បានដំឡើង KOOMPI Remote ឡើងវិញ ឬប្ដូរឧបករណ៍ប៉ុណ្ណោះ។ បើមិនដូច្នោះទេ អាចមាននរណាម្នាក់កំពុងក្លែងខ្លួនជាឧបករណ៍នេះ។`,
    confirm: "ទុកចិត្ត ហើយភ្ជាប់",
  },

  authFailed: {
    title: (who) => `មានការព្យាយាមពាក្យសម្ងាត់ខុសពី ${who}`,
    attempts: (n) => `ខុស ${n} ដង`,
    locked: (time) => `ការចូលដោយពាក្យសម្ងាត់ត្រូវបានផ្អាករហូតដល់ ${time}`,
  },

  passwordDialog: {
    title: "ពាក្យសម្ងាត់ការចូលប្រើគ្មានអ្នកចាំ",
    body: "អ្នកដែលដឹងពាក្យសម្ងាត់នេះ អាចភ្ជាប់មកឧបករណ៍នេះ ដោយមិនចាំបាច់ឱ្យអ្នកទទួលយករាល់ពេល។",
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
    too_many_attempts: "បញ្ចូលពាក្យសម្ងាត់ខុសច្រើនដងពេក។ សូមរង់ចាំមួយសន្ទុះ រួចព្យាយាមម្ដងទៀត។",
    declined: "អ្នកប្រើម្ខាងទៀតបានបដិសេធការតភ្ជាប់។",
    accept_timeout: "គ្មាននរណាឆ្លើយតបសំណើទាន់ពេលទេ។",
    incoming_disabled: "ឧបករណ៍ម្ខាងទៀតមិនទទួលការតភ្ជាប់នៅពេលនេះទេ។",
    peer_offline: "ឧបករណ៍ម្ខាងទៀតកំពុងអហ្វឡាញ។",
    peer_not_found: "គ្មានឧបករណ៍ណាមានលេខសម្គាល់នេះទេ។ សូមពិនិត្យលេខម្ដងទៀត។",
    self_connect: "នេះជាលេខសម្គាល់របស់ឧបករណ៍នេះផ្ទាល់។",
    rate_limited: "ព្យាយាមច្រើនដងពេក។ សូមរង់ចាំមួយនាទី រួចព្យាយាមម្ដងទៀត។",
    server_busy: "ម៉ាស៊ីនមេកំពុងរវល់។ សូមព្យាយាមម្ដងទៀតបន្តិចទៀត។",
    server_unreachable: "មិនអាចទាក់ទងម៉ាស៊ីនមេតភ្ជាប់បានទេ។ សូមពិនិត្យអ៊ីនធឺណិតរបស់អ្នក។",
    // REVIEW: technical warning; make sure "identity key has changed" reads as a safety stop, not an error.
    identity_mismatch:
      "កូនសោសម្គាល់អត្តសញ្ញាណរបស់ឧបករណ៍ម្ខាងទៀតបានផ្លាស់ប្ដូរ។ ការតភ្ជាប់ត្រូវបានបញ្ឈប់ ដើម្បីសុវត្ថិភាពរបស់អ្នក។",
    identity_changed:
      "កូនសោសុវត្ថិភាពរបស់ឧបករណ៍នេះបានផ្លាស់ប្ដូរ តាំងពីអ្នកភ្ជាប់លើកមុន។ អាចមាននរណាម្នាក់កំពុងក្លែងខ្លួនជាឧបករណ៍នេះ។",
    auth_timeout: "អ្នកមិនបានបញ្ចូលពាក្យសម្ងាត់ទាន់ពេលទេ។",
    handshake_timeout: "មិនអាចបង្កើតការតភ្ជាប់សុវត្ថិភាពបានទាន់ពេលទេ។",
    network_error: "បញ្ហាបណ្ដាញបានរំខានការតភ្ជាប់។",
    connection_lost: "ការតភ្ជាប់បានដាច់៖ ឧបករណ៍ម្ខាងទៀតឈប់ឆ្លើយតប។",
    timed_out: "ការតភ្ជាប់អស់ពេល។",
    // REVIEW: "protocol error" simplified to "data this version doesn't understand".
    protocol_error: "ឧបករណ៍ម្ខាងទៀតបានផ្ញើទិន្នន័យដែលកំណែនេះមិនស្គាល់។ សូមធ្វើបច្ចុប្បន្នភាពកម្មវិធីទាំងសងខាង។",
    ended_by_me: "អ្នកបានបញ្ចប់វគ្គ។",
    ended_by_peer: "ម្ខាងទៀតបានបញ្ចប់វគ្គ។",
    declined_by_me: "អ្នកបានបដិសេធសំណើ។",
    viewer_cancelled: "សំណើត្រូវបានដកវិញ។",
    viewer_left: "អ្នកមើលបានចាកចេញពីវគ្គ។",
    capture_failed: "មិនអាចថតអេក្រង់របស់ឧបករណ៍នេះបានទេ។",
    other: "មានបញ្ហាអ្វីមួយកើតឡើង។",
  },
  // Khmer has no plural forms; the count reads the same for 1 and many.
  wrongPasswordLeft: (n) => `ពាក្យសម្ងាត់មិនត្រឹមត្រូវ។ នៅសល់ ${n} ដងទៀត។`,

  errors: {
    generic: "មានបញ្ហាអ្វីមួយកើតឡើង",
    connectFailed: "មិនអាចចាប់ផ្ដើមការតភ្ជាប់បានទេ",
    selfConnect: "នេះជាលេខសម្គាល់របស់ឧបករណ៍នេះផ្ទាល់",
    loadFailed: "មិនអាចផ្ទុកទិន្នន័យពីសេវា KOOMPI Remote បានទេ",
    fullscreenFailed: "មិនអាចប្រើពេញអេក្រង់បានទេ",
    failed: {
      disconnect: "មិនអាចផ្ដាច់បានទេ",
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
      remove: "មិនអាចដកចេញបានទេ",
      delete: "មិនអាចលុបបានទេ",
      copy: "មិនអាចចម្លងបានទេ",
      forgetKey: "មិនអាចប្ដូរកូនសោសុវត្ថិភាពបានទេ",
    },
  },

  // The macOS menu bar. "KOOMPI Remote" stays in Latin script.
  menu: {
    about: "អំពី KOOMPI Remote",
    settings: "ការកំណត់…",
    // REVIEW: macOS "Services" submenu
    services: "សេវាកម្ម",
    hide: "លាក់ KOOMPI Remote",
    // REVIEW
    hideOthers: "លាក់កម្មវិធីផ្សេង",
    showAll: "បង្ហាញទាំងអស់",
    // REVIEW: "Quit" (close the app completely)
    quit: "ចាកចេញពី KOOMPI Remote",
    file: "ឯកសារ",
    connect: "ភ្ជាប់ទៅលេខសម្គាល់…",
    addDevice: "បន្ថែមឧបករណ៍…",
    // REVIEW
    closeWindow: "បិទផ្ទាំងវីនដូ",
    edit: "កែសម្រួល",
    // REVIEW: Undo / Redo
    undo: "មិនធ្វើវិញ",
    redo: "ធ្វើវិញ",
    cut: "កាត់",
    copy: "ចម្លង",
    paste: "បិទភ្ជាប់",
    selectAll: "ជ្រើសទាំងអស់",
    // REVIEW: the "View" menu
    view: "ទិដ្ឋភាព",
    home: "ទំព័រដើម",
    // REVIEW: previous / next tab (title-strip tabs)
    previousTab: "បង្ហាញផ្ទាំងមុន",
    nextTab: "បង្ហាញផ្ទាំងបន្ទាប់",
    fullScreen: "ពេញអេក្រង់",
    session: "វគ្គ",
    screen: "អេក្រង់ និងគុណភាព…",
    keyboard: "ក្ដារចុច និងក្ដារតម្បៀតខ្ទាស់…",
    chat: "បង្ហាញការជជែក",
    // REVIEW: stop sending this keyboard to the other computer
    releaseKeyboard: "ឈប់ផ្ញើក្ដារចុចទៅម្ខាងទៀត",
    endSession: "បញ្ចប់វគ្គ",
    window: "វីនដូ",
    // REVIEW: Minimize / Zoom (window)
    minimize: "បង្រួម",
    zoom: "ពង្រីក",
    // REVIEW
    bringAllToFront: "នាំវីនដូទាំងអស់មកខាងមុខ",
    help: "ជំនួយ",
    reportProblem: "រាយការណ៍បញ្ហា…",
    // REVIEW: "KOOMPI Products" (View menu)
    products: "ផលិតផល KOOMPI",
  },

  dev: {
    menu: "ផ្នែកខាងក្រោយសាកល្បង (mock)",
    badge: "Mock",
    incoming: "ក្លែងសំណើភ្ជាប់ចូល",
    authFailed: "ក្លែងការព្យាយាមពាក្យសម្ងាត់ខុស",
    incomingWithdrawn: "សំណើភ្ជាប់ចូលដែលត្រូវដកវិញ",
    peerChat: "ម្ខាងទៀតផ្ញើសារ",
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
