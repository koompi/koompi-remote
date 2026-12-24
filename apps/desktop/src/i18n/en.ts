import type { NotificationLabels, SessionReasonCode, TransferReasonCode, UpdateErrorCode } from "../lib/bridge/contract";

/**
 * English UI strings: the reference shape for every language. `km.ts` is typed
 * as `Strings` (= typeof en), so the compiler rejects a key that is missing or
 * extra in either file. Peer IDs and other technical numbers are passed in
 * already formatted (Latin digits) — never format them here.
 */
export const en = {
  app: {
    name: "KOOMPI Remote",
    home: "Home",
    sessionsLabel: "Open sessions",
    settings: "Settings",
    closeTab: (name: string) => `Close ${name}`,
  },

  network: {
    online: "Online",
    connecting: "Connecting",
    offline: "Offline",
    tooltip: (server: string) => `Rendezvous server: ${server}`,
  },

  common: {
    cancel: "Cancel",
    close: "Close",
    save: "Save",
    saved: "Saved",
    remove: "Remove",
    delete: "Delete",
    edit: "Edit",
    copy: "Copy",
    copied: "Copied to clipboard",
    connect: "Connect",
    retry: "Retry",
    apply: "Apply",
    unknown: "Unknown",
    /** Under a minute ago; longer spans come from Intl.RelativeTimeFormat. */
    justNow: "Just now",
    showPassword: "Show password",
    hidePassword: "Hide password",
  },

  /**
   * Relative times and dates when the webview's Intl has no data for the
   * locale (some Chromium builds ship without Khmer). Match Intl's output.
   */
  time: {
    minutesAgo: (n: number) => `${n} min. ago`,
    hoursAgo: (n: number) => `${n} hr. ago`,
    yesterday: "Yesterday",
    daysAgo: (n: number) => `${n} days ago`,
    months: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    date: (day: number, month: string, year: number) => `${month} ${day}, ${year}`,
  },

  home: {
    /** The two halves of Home: give help (my address) and get it (connect). */
    getHelp: "Get help",
    getHelpHint: "Give this address to your helper.",
    helpSomeone: "Help someone",
    yourDevices: "Your devices",
    yourId: "Your address",
    /** Online, waiting for the server to give this device its address. */
    idPending: "Getting your address…",
    /** Offline before the first registration: no address yet. */
    idOffline: "Shown when you're online",
    copyId: "Copy address",
    unattended: "Unattended access",
    unattendedStateOn: "On",
    unattendedStateOff: "Off",
    setPassword: "Set password",
    changePassword: "Change",
    incomingDisabled: "Incoming connections are off",

    remoteDeviceHint: "Enter the other computer's address.",
    addressPlaceholder: "123 456 789",
    addressInvalid: "Use 9 digits, e.g. 123 456 789",
    addPassword: "Use a password",
    passwordLabel: "Unattended password",
    suggestions: "Suggestions",
    favourites: "Favourites",
    fromAddressBook: "Address book",
    fromRecent: "Recent",

    recent: "Recent",
    addressBook: "Address book",
    recentEmptyTitle: "No recent connections",
    recentEmpty: "Computers you connect to appear here.",
  },

  koompiApps: {
    /** Home strip promoting other KOOMPI software (lib/koompiApps.ts). */
    title: "More from KOOMPI",
    planned: "Planned",
    previous: "Previous",
    next: "Next",
    /** The whole item is one button; `tagline` comes without its final full stop. */
    itemLabel: (name: string, tagline: string, planned: boolean) =>
      `${name}: ${tagline}.${planned ? " Planned." : ""} Opens in your browser.`,
  },

  products: {
    /**
     * The KOOMPI products page (features/products/ProductsView.tsx), in the Home tab.
     * Each product's description and facts are in the products list (lib/koompiProducts.ts).
     */
    seeAll: "See all",
    /** Contains the visible "See all", so speech control finds it. */
    seeAllLabel: "See all KOOMPI products",
    seeAllProducts: "See KOOMPI products",
    back: "Home",
    backLabel: "Back to Home",
    title: "KOOMPI products",
    lead: "Software, school labs and computers from KOOMPI, Cambodia.",
    software: "Software",
    schools: "For schools",
    computers: "Computers",
    from: (usd: number) => `From $${usd}`,
    perMinistation: (usd: number) => `From $${usd} per Ministation`,
    /** Under the last section when a product shows a price. The list can change online, so no date. */
    pricesNote: "Starting prices in US dollars. The website has today's prices.",
    estimate: "Get an estimate",
    visitSite: "Visit koompi.com",
    /** Each card is one button; its description is read after this. */
    cardLabel: (name: string, price: string | null, host: string) =>
      `${name}${price ? `, ${price}` : ""}. Opens ${host} in your browser.`,
  },

  recent: {
    actions: (name: string) => `Actions for ${name}`,
    addToAddressBook: "Add to address book",
    inAddressBook: "In address book",
    remove: "Remove from recent",
    removed: "Removed from recent sessions",
    noPreview: "No preview",
    /** A session with this device is open right now. */
    inSession: "Connected",
  },

  contacts: {
    search: "Search address book",
    searchPlaceholder: "Search by name, address or tag",
    filter: "Filter",
    all: "All",
    favourites: "Favourites",
    add: "Add device",
    empty: "Your address book is empty",
    emptyHint: "Save devices you connect to often.",
    noMatches: "No devices match your search",
    colName: "Name",
    colAddress: "Address",
    colTags: "Tags",
    colLastSeen: "Last connected",
    colActions: "Actions",
    never: "Never",
    favourite: "Favourite",
    toggleFavourite: (name: string) => `Favourite ${name}`,
    actions: (name: string) => `Actions for ${name}`,
    deleteConfirmTitle: "Remove from address book?",
    deleteConfirmBody: (name: string) => `${name} will be removed. Recent sessions are kept.`,
    deleted: "Device removed",
    editTitle: "Edit device",
    addTitle: "Add device",
    alias: "Name",
    aliasPlaceholder: "e.g. Office iMac",
    address: "Address",
    tags: "Tags",
    tagsPlaceholder: "Add a tag and press Enter",
    tagsHint: "Group devices, e.g. Office, Family, Lab.",
    removeTag: "Remove tag",
    markFavourite: "Show in favourites",
    duplicate: "Already in your address book",
    saved: "Address book updated",
  },

  notices: {
    /** Compact notices at the top of Home (features/home/HomeNotices.tsx). */
    offlineTitle: "Can't reach the KOOMPI server",
    offlineBody: "Check your internet, or the server in Settings.",
    retry: "Try again",
    /** macOS only, until Screen Recording and Accessibility are granted. */
    permissionsTitle: "Allow screen sharing on this Mac",
    /** `names`: the missing macOS panes, joined with `and`. */
    permissionsBody: (names: string) => `Turn on ${names}.`,
    and: " and ",
    openSettings: "Open System Settings",
    /** Linux with Wayland: the desktop asks in its own window, once. */
    linuxTitle: "Allow screen sharing on this computer",
    linuxBody: "Your desktop asks once. Choose your screen and allow control.",
    linuxAllow: "Allow",
    /** Sharing was allowed without control (GNOME has a switch for it, off at first). */
    linuxSeeOnlyTitle: "Others can see this screen but not control it",
    linuxSeeOnlyBody: "Allow it again and turn on remote control.",
    screenRecording: "Screen Recording",
    accessibility: "Accessibility",
    later: "Later",
  },

  /**
   * Automatic updates (app/updates.ts): the Home notice, Settings › About and
   * the gear's label. Nothing installs until the user restarts.
   */
  updates: {
    /** Home notice title; `version` is the new one, e.g. "0.1.5". */
    readyTitle: (version: string) => `KOOMPI Remote ${version} is ready`,
    readyBody: "Restart to use it.",
    /** Restart waits while someone is connected (either way). */
    finishSession: "Finish your session first.",
    restart: "Restart to update",
    whatsNew: "What's new",
    later: "Later",
    restartingTitle: "Restarting to update…",
    restartingBody: "It will close and reopen by itself.",
    failedTitle: "KOOMPI Remote couldn't update",
    /** Settings › About: the version row's label. */
    version: (version: string) => `Version ${version}`,
    /** Under the version before any check has finished. */
    autoHint: "Checks for updates by itself and asks before installing.",
    check: "Check for updates",
    checking: "Checking for updates…",
    upToDate: "You have the latest version",
    /** `when`: a time today ("3:05 PM"), else "Yesterday" or a date. */
    lastChecked: (when: string) => `Last checked: ${when}`,
    downloading: (version: string) => `Downloading version ${version}…`,
    /** Sizes come from formatBytes ("12.4 MB of 48 MB"). */
    downloadProgress: (done: string, total: string) => `${done} of ${total}`,
    ready: (version: string) => `Version ${version} is ready`,
    /** The title strip's gear while an update is ready (it wears a small dot). */
    settingsLabel: "Settings (update ready)",
    notesFailed: "Couldn't open the release notes",
  },

  /** Why a check, download or install failed (`UpdateStatus.errorCode`, `install_update`'s refusal). */
  updateErrors: {
    offline: "Couldn't check for updates. Check your internet.",
    bad_signature: "Not installed: the download couldn't be verified as KOOMPI's. It will try again later.",
    session_active: "Finish your session first.",
    failed: "The update couldn't finish. It will try again later.",
  } satisfies Record<UpdateErrorCode, string>,

  session: {
    connectingTitle: "Connecting",
    connectingTo: (who: string) => `Connecting securely to ${who}…`,
    awaitingTitle: "Waiting for approval",
    awaitingBody: (who: string) => `Ask the person at ${who} to accept on their screen.`,
    authenticatingTitle: "Checking password",
    authenticatingBody: "Verifying the unattended-access password…",
    failedTitle: "Couldn't connect",
    closedTitle: "Session ended",
    detail: (text: string) => `Details: ${text}`,
    reconnect: "Reconnect",
    closeTab: "Close tab",
    cancel: "Cancel",
    waitingForVideo: "Waiting for the screen…",
    remoteScreen: (who: string) => `Remote screen of ${who}`,
    releaseHint: "Hold Esc to reach the session controls.",
    viewOnly: "View only",
    viewOnlyHint: "The other side hasn't allowed mouse and keyboard control.",
    encrypted: "End-to-end encrypted",
    /** Session toolbar: the verified key of the other device. */
    securityInfo: "Connection security",
    fingerprintTitle: "Security key of the other device",
    fingerprintHint: "Nobody is in between if the other side sees this code in Settings › About.",
    fingerprintPending: "Not verified yet",
    /** Toasts for a session tab that is not in front. */
    endedToast: (who: string) => `Session with ${who} ended`,
    failedToast: (who: string) => `Couldn't connect to ${who}`,

    passwordTitle: "Password required",
    passwordBody: (who: string) => `${who} needs its unattended-access password.`,
    passwordLabel: "Password",
    passwordSubmit: "Unlock",
    passwordAskInstead: "Cancel",
  },

  toolbar: {
    label: "Session controls",
    /** Session dock buttons; each opens a popover. */
    screenQuality: "Screen & quality",
    /** Short dock label for screenQuality (which stays the button's accessible name). */
    screen: "Screen",
    keyboardClipboard: "Keyboard & clipboard",
    /** Short dock label for keyboardClipboard (which stays the button's accessible name). */
    keyboard: "Keyboard",
    end: "End",
    endSession: "End session",
    display: "Display",
    displayPrimary: "primary",
    quality: "Quality",
    qualitySpeed: "Speed",
    qualitySpeedHint: "Lower resolution, smoothest motion",
    qualityBalanced: "Balanced",
    qualityBalancedHint: "Good for most connections",
    qualityBest: "Best",
    qualityBestHint: "Full resolution, needs fast internet",
    scaling: "Scaling",
    fit: "Fit",
    fitHint: "Fit to window",
    actual: "1:1",
    actualHint: "Actual size, pixel for pixel",
    clipboard: "Clipboard sync",
    clipboardOn: "Clipboard sync is on",
    clipboardOff: "Clipboard sync is off",
    clipboardDenied: "The other side didn't allow the clipboard",
    chat: "Chat",
    keys: "Send keys",
    fullscreen: "Full screen",
    exitFullscreen: "Exit full screen",
    stats: (fps: number, rate: string, latency: string) => `${Math.round(fps)} fps · ${rate} · ${latency}`,
    latencyUnknown: "– ms",
  },

  keys: {
    sectionSystem: "System",
    sectionClipboard: "Clipboard",
    ctrlAltDel: "Security screen",
    ctrlShiftEsc: "Task Manager",
    altTab: "Switch apps",
    altF4: "Close window",
    winL: "Lock screen",
    super: "Windows / Super key",
    cmdSpace: "Spotlight",
    cmdTab: "Switch apps (macOS)",
    printScreen: "Print Screen",
    sendClipboard: "Send my clipboard text",
    sendClipboardHint: "Pastes into the remote clipboard",
    clipboardEmpty: "Your clipboard has no text",
    clipboardSent: "Clipboard text sent",
    clipboardUnavailable: "Couldn't read the clipboard",
  },

  chat: {
    title: "Chat",
    open: "Open chat",
    with: (who: string) => `With ${who}`,
    empty: "Messages are end-to-end encrypted.",
    placeholder: "Write a message",
    send: "Send",
    you: "You",
    newMessage: (who: string) => `New message from ${who}`,
  },

  incoming: {
    title: (name: string) => `${name} wants to connect`,
    subtitle: (id: string, os: string) => `${id} · ${os}`,
    permissionsTitle: "Allow this session to",
    view: "View the screen",
    viewHint: "Always included",
    control: "Control mouse and keyboard",
    clipboard: "Use the clipboard",
    files: "Transfer files",
    /** Under the Files permission (incoming request, Settings). */
    filesHint: "Both ways. Saved in Downloads, never opened.",
    notRequested: "Not requested",
    accept: "Accept",
    dismiss: "Decline",
    countdown: (s: number) => `Declines in ${s} s`,
    timeLeft: "Time left to answer",
    cancelled: "Request withdrawn or expired",
    queued: (n: number) => `${n} more waiting`,
  },

  hostBanner: {
    regionLabel: "Sessions controlling this device",
    title: (who: string) => `${who} is connected to this device`,
    since: (time: string) => `since ${time}`,
    control: "Control",
    clipboard: "Clipboard",
    /** The file transfer permission switch (both directions). */
    files: "Files",
    /** Opens the Files panel for this session (send files, see what arrived). */
    sendFiles: "Send files",
    end: "End session",
    ended: (who: string) => `Session with ${who} ended`,
  },

  /** Windows only: controlling windows that run as administrator (docs/ARCHITECTURE.md §5.8). */
  admin: {
    label: "Administrator apps",
    hintOn: "Others can control apps that run as administrator, such as Windows Terminal (Admin), until you close KOOMPI Remote.",
    hintAvailable: "Others can't click or type in apps that run as administrator, such as Windows Terminal (Admin), until you restart KOOMPI Remote as administrator.",
    hintStandard: "Others can't click or type in apps that run as administrator. Sign in to Windows with an administrator account to allow it.",
    hintAlwaysOn: "Others can control apps that run as administrator, such as Windows Terminal (Admin).",
    always: "Always open as administrator",
    alwaysHint: "Windows doesn't ask each time. If you turn this off, it applies the next time you open KOOMPI Remote.",
    on: "On",
    off: "Off",
    /** Home, once after an update; setup asks the same in its own page (windows/hooks.nsh). */
    askTitle: "Let your helper control administrator apps?",
    askBody: "Such as Windows Terminal (Admin). You can change this later in Settings › Permissions.",
    notNow: "Not now",
    /** Host banner button; opens the confirmation. */
    allow: "Allow administrator apps",
    confirmTitle: "Restart as administrator?",
    confirmAlwaysTitle: "Allow administrator apps?",
    confirmAlways: "From now on KOOMPI Remote always opens as administrator on this computer. You can turn this off in Settings › Permissions.",
    confirmAllow: "Allow",
    confirmBody:
      "The other person can then control everything on this computer, including apps that run as administrator. Only do this for someone you trust.",
    confirmSteps: "Choose Yes when Windows asks. Any open session ends, so the other person must connect again. Your address stays the same.",
    confirm: "Restart",
    declined: "Not restarted: Windows didn't get a Yes",
  },

  /**
   * File transfer (docs/ARCHITECTURE.md §3.1): the Files panel (session dock and
   * host banner), the drop overlay on the remote screen, and toasts. Sizes come
   * in already formatted (Latin digits, KB / MB / GB).
   */
  files: {
    /** Dock button (short label) and the panel's title. */
    title: "Files",
    /** The dock button's accessible name while files are waiting or moving. */
    buttonLabel: (n: number) => (n > 0 ? `Files (${n} in progress)` : "Files"),
    send: "Send files…",
    dragHint: "Or drag files onto the remote screen.",
    savedHint: "Files you receive go to Downloads.",
    listLabel: "Files in this session",
    emptyTitle: "No files yet",
    emptyBody: "Files you send or receive appear here.",
    /** Viewer: the host has not allowed file transfer. */
    notAllowedTitle: (who: string) => `${who} hasn't allowed files`,
    notAllowedBody: "Ask them to turn on Files at the top of their screen.",
    /** Host: this computer has file transfer off for the session. */
    offTitle: "Files are turned off",
    offBody: "Turn them on to send and receive files.",
    turnOn: "Turn on",
    // One line per transfer.
    sent: "Sent",
    received: "Received",
    waiting: "Waiting",
    sendingNow: "Sending",
    receivingNow: "Receiving",
    progress: (done: string, total: string) => `${done} of ${total}`,
    savedTo: "Saved to Downloads",
    savedAs: (name: string) => `Saved to Downloads as ${name}`,
    cancel: "Cancel",
    cancelLabel: (name: string) => `Cancel ${name}`,
    showInFolder: "Show in folder",
    /** Accessible names of a transfer's progress bar. */
    sending: (name: string) => `Sending ${name}`,
    receiving: (name: string) => `Receiving ${name}`,
    // Drop overlay on the remote screen.
    dropTitle: (who: string) => `Drop to send to ${who}`,
    dropCount: (n: number) => (n === 1 ? "1 file" : `${n} files`),
    dropBody: "Saved to Downloads on the other computer.",
    dropNotConnected: "Wait for the session to connect.",
    // Toasts.
    savedToast: (name: string) => `${name} saved to Downloads`,
    savedManyToast: (n: number) => `${n} files saved to Downloads`,
    from: (who: string) => `From ${who}`,
    sendFailedToast: (name: string) => `${name} wasn't sent`,
    sendFailedManyToast: (n: number) => `${n} files weren't sent`,
    receiveFailedToast: (name: string) => `${name} wasn't received`,
    receiveFailedManyToast: (n: number) => `${n} files weren't received`,
  },

  /**
   * Why a transfer stopped (FileTransfer.reasonCode), from this side's point of
   * view: `send` for files this device sent, `receive` for files sent to it.
   */
  transferReasons: {
    send: {
      cancelled: "You cancelled it.",
      peer_cancelled: "The other side cancelled it.",
      not_allowed: "Files aren't allowed in this session.",
      too_many: "The other computer is receiving too many files. Try again in a moment.",
      folder: "Folders can't be sent yet. Send the files in it.",
      read_failed: "This file couldn't be read.",
      write_failed: "The other computer couldn't save it. Its disk may be full.",
      invalid: "Refused: something was wrong with the file.",
      connection_lost: "The session ended before the file finished.",
    } satisfies Record<TransferReasonCode, string>,
    receive: {
      cancelled: "You cancelled it.",
      peer_cancelled: "The other side cancelled it.",
      not_allowed: "Files aren't allowed in this session.",
      too_many: "Too many files were coming in at once.",
      folder: "Folders can't be sent yet.",
      read_failed: "The other computer couldn't read the file.",
      write_failed: "It couldn't be saved. Your disk may be full.",
      invalid: "Refused: something was wrong with the file.",
      connection_lost: "The session ended before the file finished.",
    } satisfies Record<TransferReasonCode, string>,
  },

  /** System notifications shown by Rust (`set_notification_labels`); "{file}" is replaced there. */
  notifications: {
    fileReceived: "{file} saved to Downloads",
  } satisfies NotificationLabels,

  /** Settings ▸ Keyboard shortcuts. The keys themselves (⌘ on macOS, Ctrl elsewhere) are not translated. */
  shortcuts: {
    inApp: "In the app",
    inSession: "In a session",
    openSettings: "Open Settings",
    typeAddress: "Type an address",
    typeAddressHint: "In Help someone, on Home.",
    home: "Show Home",
    sessionTab: "Show a session tab",
    sessionTabHint: "In the order of the tabs.",
    lastTab: "Show the last tab",
    previousTab: "Show the previous tab",
    nextTab: "Show the next tab",
    back: "Go back",
    backHint: "From KOOMPI products to Home.",
    takeKeyboardBack: "Take the keyboard back",
    takeKeyboardBackHint: "While you control the other computer, every key goes to it.",
    endSession: "End the session",
    endSessionHint: "Once the keyboard is back on this computer.",
    /** A key held down: "Hold Esc". */
    hold: "Hold {key}",
    /** Between the two ends of a range: "⌘2 to ⌘8". */
    through: "to",
  },

  settings: {
    title: "Settings",
    tabsLabel: "Settings sections",
    general: "General",
    security: "Security",
    network: "Network",
    display: "Display",
    permissions: "Permissions",
    shortcuts: "Shortcuts",
    about: "About",

    deviceName: "Device name",
    deviceNameHint: "Shown to people who connect to this device.",
    theme: "Appearance",
    themeSystem: "System",
    themeLight: "Light",
    themeDark: "Dark",
    language: "Language",
    /** Settings › General › Background (owner, 2026-12-19): the same photos as OneLab Control. */
    background: "Background",
    backgroundBody: "A photo of Cambodia behind KOOMPI Remote. The panels take on its colour.",
    photoShuffle: "New each launch",
    photoNone: "No photo",
    photos: {
      angkorWat: { place: "Angkor Wat", where: "Siem Reap" },
      bayon: { place: "Bayon, Angkor Thom", where: "Siem Reap" },
      taProhm: { place: "Ta Prohm", where: "Siem Reap" },
      banteaySrei: { place: "Banteay Srei", where: "Siem Reap" },
      royalPalace: { place: "Royal Palace", where: "Phnom Penh" },
      tonleSap: { place: "Tonle Sap", where: "A village on the water" },
      sugarPalms: { place: "Sugar palms", where: "Cambodia's national tree" },
    },

    /** Anonymous usage counts (docs/ARCHITECTURE.md §5.6). */
    privacy: "Privacy",
    usageCounts: "Send anonymous usage counts",
    usageCountsHint: "Weekly: how much the app is used and why connections fail. Never who you connect to or what you type.",
    usageShow: "See what is sent",
    usageFieldsTitle: "What a report contains",
    usageFields: [
      "A random number for this install, made on this computer, used for nothing else",
      "The app's version and language, and the operating system (Windows, macOS or Linux)",
      "Per finished day: minutes open, sessions to and from this computer and their minutes, how many used KOOMPI's server, and why connections failed (e.g. other device offline)",
      "Never: device addresses or names, IP addresses, file names, chat messages or anything you type",
    ],
    usageWhen: (destination: string) =>
      `Sent about weekly to ${destination}. Turning this off deletes unsent counts.`,
    usageNext: "Next report",
    usageNothingYet: "Nothing to send yet. Each day is sent after it ends.",
    usageToday: "Today so far (sent after the day ends)",
    usageOff: "Off: nothing is counted or sent.",
    usageDevBuild: "Development build: nothing is counted or sent.",
    usageUnavailable: "The report can't be shown right now.",
    /** Under the usage list: problem reports (§5.7) don't depend on the switch. */
    usageProblems:
      "Report a problem… is separate: it sends only when you press Send, with the report you see there.",

    acceptIncoming: "Allow incoming connections",
    acceptIncomingHint: "When off, nobody can view or control this device.",
    unattended: "Unattended access",
    unattendedHintOn: "A password is set. People who know it can connect without your approval.",
    unattendedHintOff: "No password. Every connection must be accepted on this device.",
    alwaysAsk: "Always ask for approval",
    alwaysAskHint: "Ask even when the password is right.",
    defaultPermissions: "Default permissions for incoming sessions",
    clearPassword: "Remove password",
    passwordCleared: "Unattended access turned off",

    server: "Rendezvous server",
    serverHint: "host:port, or wss:// for a server behind HTTPS. Default port: 47800.",
    serverInvalid: "Enter a host name or IP (optionally :port), or a wss:// address",
    serverStatus: "Status",
    serverApplied: "Server updated — reconnecting",

    defaultQuality: "Default quality for new sessions",

    osPermissionsIntro: "Allow these so others can see and control this device.",
    screenRecording: "Screen Recording",
    screenRecordingHint: "Needed so others can see this screen.",
    accessibility: "Accessibility",
    accessibilityHint: "Needed so others can use the mouse and keyboard.",
    /** Linux with Wayland: one question covers the screen, the mouse and the keyboard. */
    linuxSharing: "Screen, mouse and keyboard",
    linuxSeeOnly: "See only",
    linuxChooseAgain: "Choose again",
    linuxSharingHint: "Your desktop asks which screen to share. Allow it once, so others can connect when nobody is here.",
    granted: "Granted",
    denied: "Not granted",
    notDetermined: "Not requested",
    notApplicable: "Not needed",
    openSettings: "Open settings",
    refresh: "Check again",

    version: "Version",
    deviceId: "Address",
    fingerprint: "Key fingerprint",
    fingerprintHint: "Compare with the other side to verify the connection.",
    os: "Operating system",
    unavailable: "Unavailable",
    copyFingerprint: "Copy fingerprint",
    tagline: "Secure remote desktop by KOOMPI",
    /** Credit for the Kbach Khmer ornaments in the Home backdrop (assets/kbach/ATTRIBUTION.md). */
    ornamentCredit: "Kbach ornaments: Suon May Sophanith (suonmaysophanith.com)",
  },

  /** reasonCode "identity_changed": the peer's pinned key differs. */
  identity: {
    title: "Security warning",
    trust: "Trust the new key and connect",
    confirmTitle: "Trust the new security key?",
    confirmBody: (who: string) =>
      `Only continue if the owner of ${who} confirms they reinstalled KOOMPI Remote or replaced the device. Otherwise someone may be pretending to be it.`,
    confirm: "Trust and connect",
  },

  /** Host side: the `auth-failed` event. */
  authFailed: {
    title: (who: string) => `Wrong password attempt from ${who}`,
    attempts: (n: number) => (n === 1 ? "1 failed attempt" : `${n} failed attempts`),
    locked: (time: string) => `Password logins paused until ${time}`,
  },

  /**
   * Report a Problem… (docs/ARCHITECTURE.md §5.7): Settings › About and
   * Help › Report a Problem…. Sentence case in the window (DESIGN.md).
   */
  problems: {
    title: "Report a problem",
    intro: "Tell KOOMPI what went wrong. You can see everything before it's sent.",
    /** Settings › About: the row and its button. */
    rowLabel: "Something not working?",
    rowHint: "Tell KOOMPI. Offline reports are sent when you're back online.",
    open: "Report a problem…",
    what: "What happened?",
    whatPlaceholder: "For example: after I connect, the other screen stays black.",
    whatHint: "What you were doing, and what happened instead.",
    whatRequired: "Describe what happened.",
    whatTooLong: (max: number) => `Too long: at most ${max} characters.`,
    whatTooManyLines: (max: number) => `Too long: at most ${max} lines.`,
    /** The counter under "What happened?" (characters, Khmer counted per character). */
    count: (n: number, max: number) => `${n} / ${max}`,
    contact: "How can KOOMPI reach you?",
    contactPlaceholder: "Phone number or Telegram",
    contactHint: "Optional. Only if you want a reply.",
    contactTooLong: (max: number) => `Too long: at most ${max} characters.`,
    includeId: "Include my Remote ID",
    /** `id` is this computer's ID, already formatted ("123 456 789"). */
    includeIdHint: (id: string) => `${id}. Helps KOOMPI check this computer's connections.`,
    includeIdPending: "This computer has no ID yet.",
    show: "See what's sent",
    sentTo: (destination: string) => `Sent to ${destination}, exactly as shown above.`,
    offline:
      "No internet? It waits here up to 30 days and is sent when you're back online.",
    devBuild: "Development build: Send only saves the report on this computer.",
    waiting: (n: number) =>
      n === 1 ? "1 earlier report is waiting to be sent." : `${n} earlier reports are waiting to be sent.`,
    previewUnavailable: "The report can't be shown right now.",
    send: "Send",
    sent: "Report sent",
    sentHint: "Thank you. KOOMPI has it.",
    queued: "Report saved",
    queuedHint: "It will be sent when you're online.",
    queuedDevBuild: "This development build doesn't send reports.",
    failed: "Couldn't send the report",
  },

  passwordDialog: {
    title: "Unattended access password",
    body: "Anyone with this password can connect without your approval.",
    password: "New password",
    confirm: "Confirm password",
    tooShort: "Use at least 8 characters",
    mismatch: "Passwords don't match",
    save: "Save password",
    saved: "Password saved",
  },

  /**
   * Why a session is waiting, failed or ended (SessionInfo.reasonCode).
   * Written to work for both the viewer and the host side.
   */
  reasons: {
    password_required: "This device needs its unattended-access password.",
    wrong_password: "Wrong password.",
    too_many_attempts: "Too many wrong passwords. Wait a while, then try again.",
    declined: "The other side declined.",
    accept_timeout: "Nobody answered the request in time.",
    incoming_disabled: "The other device isn't accepting connections.",
    peer_offline: "The remote device is offline.",
    peer_not_found: "No device has this address. Check the number.",
    self_connect: "That is this device's own address.",
    rate_limited: "Too many attempts. Wait a minute, then try again.",
    server_busy: "The server is busy. Try again shortly.",
    server_unreachable: "Can't reach the server. Check your internet.",
    identity_mismatch: "Stopped for your safety: the other device's security key changed.",
    identity_changed:
      "This device's security key changed since you last connected. Someone may be pretending to be it.",
    auth_timeout: "You didn't enter the password in time.",
    handshake_timeout: "The secure connection couldn't be set up in time.",
    network_error: "A network problem interrupted the connection.",
    connection_lost: "Connection lost: the other device stopped responding.",
    timed_out: "The connection timed out.",
    protocol_error: "App versions don't match. Update both apps.",
    ended_by_me: "You ended the session.",
    ended_by_peer: "The other side ended the session.",
    declined_by_me: "You declined the request.",
    viewer_cancelled: "The request was withdrawn.",
    viewer_left: "The viewer left the session.",
    capture_failed: "This device's screen couldn't be captured.",
    other: "Something went wrong.",
  } satisfies Record<SessionReasonCode, string>,
  /** reasonCode "wrong_password" with SessionInfo.attemptsLeft. */
  wrongPasswordLeft: (n: number) =>
    n === 1 ? "Wrong password. 1 attempt left." : `Wrong password. ${n} attempts left.`,

  errors: {
    generic: "Something went wrong",
    connectFailed: "Couldn't start the connection",
    selfConnect: "That is this device's own address",
    loadFailed: "Couldn't load data",
    fullscreenFailed: "Full screen is not available",
    /** Toast titles when a command fails; the (English) detail is shown under them. */
    failed: {
      disconnect: "Couldn't disconnect",
      sendPassword: "Couldn't send the password",
      switchDisplay: "Couldn't switch the display",
      changeQuality: "Couldn't change the quality",
      clipboardSync: "Couldn't change clipboard sync",
      sendClipboard: "Couldn't send the clipboard text",
      sendChat: "Couldn't send the message",
      accept: "Couldn't accept the request",
      updatePermissions: "Couldn't change the permissions",
      endSession: "Couldn't end the session",
      save: "Couldn't save",
      savePassword: "Couldn't save the password",
      openSettings: "Couldn't open System Settings",
      adminAlways: "Couldn't change how KOOMPI Remote opens",
      restartAsAdmin: "Couldn't restart as administrator",
      remove: "Couldn't remove it",
      delete: "Couldn't delete it",
      copy: "Couldn't copy",
      forgetKey: "Couldn't replace the security key",
      sendFiles: "Couldn't send the files",
      cancelTransfer: "Couldn't cancel it",
      showInFolder: "Couldn't show the file",
    },
  },

  /**
   * The macOS menu bar (src-tauri/src/menu.rs). Title case and a trailing
   * ellipsis where a command asks for more before it acts: macOS menu style.
   */
  menu: {
    about: "About KOOMPI Remote",
    settings: "Settings…",
    services: "Services",
    hide: "Hide KOOMPI Remote",
    hideOthers: "Hide Others",
    showAll: "Show All",
    quit: "Quit KOOMPI Remote",
    file: "File",
    connect: "Connect to Address…",
    addDevice: "Add Device…",
    closeWindow: "Close Window",
    edit: "Edit",
    undo: "Undo",
    redo: "Redo",
    cut: "Cut",
    copy: "Copy",
    paste: "Paste",
    selectAll: "Select All",
    view: "View",
    home: "Home",
    previousTab: "Show Previous Tab",
    nextTab: "Show Next Tab",
    fullScreen: "Enter Full Screen",
    session: "Session",
    screen: "Screen & Quality…",
    keyboard: "Keyboard & Clipboard…",
    files: "Files…",
    chat: "Show Chat",
    releaseKeyboard: "Release Keyboard",
    endSession: "End Session",
    window: "Window",
    minimize: "Minimize",
    zoom: "Zoom",
    bringAllToFront: "Bring All to Front",
    help: "Help",
    reportProblem: "Report a Problem…",
    products: "KOOMPI Products",
  },

  dev: {
    menu: "Mock backend",
    badge: "Mock",
    incoming: "Simulate incoming request",
    authFailed: "Simulate wrong-password attempt",
    incomingWithdrawn: "Incoming request that is withdrawn",
    peerChat: "Peer sends a chat message",
    peerFile: "Peer sends a file",
    peerFileFails: "Peer sends a file that fails",
    failTransfer: "Active transfers fail (disk full)",
    peerFilesOff: "Peer turns files off",
    peerFilesOn: "Peer turns files on",
    dragFiles: "Drag 2 files over the screen",
    updates: "Updates",
    updateAvailable: "A newer version is available",
    updateUpToDate: "No update (up to date)",
    updateOffline: "Update check fails: offline",
    updateBadSignature: "Update fails: bad signature",
    updateFailed: "Update fails: other error",
    toggleNetwork: "Toggle network online / offline",
    resetPermissions: "Reset OS permissions",
    reset: "Reset mock data",
    scenarios: "Test addresses",
    scenarioFail: "999 999 999 — peer offline",
    scenarioPassword: "222 222 222 — password “koompi”",
    scenarioReject: "333 333 333 — request declined",
    scenarioDrop: "444 444 444 — drops after 20 s",
    scenarioViewOnly: "555 555 555 — view only",
    scenarioIdentity: "666 666 666 — security key changed",
  },
};

export type Strings = typeof en;
