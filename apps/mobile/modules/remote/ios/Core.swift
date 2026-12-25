import ExactAppModules
import Foundation
import KrMobile
import UIKit

/// The Rust core (crates/kr-mobile) in this process.
enum Core {
  /// Copies of picked files, kept only while they're being sent.
  static let outgoing = FileManager.default.temporaryDirectory.appendingPathComponent("outgoing")

  private static let queue = DispatchQueue(label: "org.koompi.remote.core", qos: .userInitiated)

  /// Starts the core once. False if its folder can't be used.
  @MainActor static let started: Bool = {
    let files = FileManager.default
    try? files.removeItem(at: outgoing)
    let data = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("remote")
    let received = files.urls(for: .cachesDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("received")
    // Received files can be saved during their session only.
    try? files.removeItem(at: received)
    for folder in [data, received] {
      try? files.createDirectory(at: folder, withIntermediateDirectories: true)
    }
    let device = UIDevice.current
    let info = Bundle.main.infoDictionary ?? [:]
    let config: [String: String] = [
      "dataDir": data.path,
      "receivedDir": received.path,
      "deviceName": device.name,
      "os": "\(device.systemName) \(device.systemVersion)",
      "version": info["CFBundleShortVersionString"] as? String ?? "",
    ]
    guard kr_start(json(config)) else { return false }
    // The key is this device's identity. Restored from a backup onto a second
    // device, both would answer to one ID.
    var key = data.appendingPathComponent("identity.key")
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try? key.setResourceValues(values)
    NotificationCenter.default.addObserver(
      forName: UIApplication.willEnterForegroundNotification, object: nil, queue: nil
    ) { _ in
      queue.async { _ = send("resume", [:]) }
    }
    return true
  }()

  /// Runs a command. Answers "" or the reason it was refused.
  @MainActor static func call(_ name: String, _ args: [String: Any] = [:]) async -> String {
    await reply(name, args).error
  }

  /// Runs a command that answers with text.
  @MainActor static func reply(_ name: String, _ args: [String: Any]) async -> (text: String, error: String) {
    guard started else { return ("", "not_started") }
    let body = json(args)
    return await withCheckedContinuation { done in
      queue.async { done.resume(returning: send(name, body)) }
    }
  }

  /// Presses and releases keys together, like "ControlLeft+KeyC".
  static func press(_ keys: String) {
    queue.async { _ = send("pressKeys", ["keys": keys]) }
  }

  private static func send(_ name: String, _ args: [String: Any]) -> (text: String, error: String) {
    send(name, json(args))
  }

  private static func send(_ name: String, _ args: String) -> (text: String, error: String) {
    guard let text = take(kr_call(name, args)),
      let reply = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any]
    else { return ("", "other") }
    return (reply["ok"] as? String ?? "", reply["error"] as? String ?? "")
  }

  /// Copies a string of the core and gives it back.
  static func take(_ text: UnsafeMutablePointer<CChar>?) -> String? {
    guard let text else { return nil }
    defer { kr_free(text) }
    return String(cString: text)
  }

  private static func json(_ value: [String: Any]) -> String {
    (try? JSONSerialization.data(withJSONObject: value)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
  }

  /// Every new state, on a thread of its own: the core lets it sleep until
  /// something changes.
  static func states() -> AsyncStream<RemoteState> {
    AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
      let ended = Flag()
      continuation.onTermination = { _ in ended.raise() }
      let thread = Thread {
        let decoder = JSONDecoder()
        var seen: UInt64 = 0
        while !ended.raised {
          let text = take(kr_next_state(seen, 500))
          if let copied = take(kr_take_clipboard()) {
            DispatchQueue.main.async { UIPasteboard.general.string = copied }
          }
          guard let text else { continue }
          do {
            let state = try decoder.decode(RemoteState.self, from: Data(text.utf8))
            seen = UInt64(state.revision)
            continuation.yield(state)
          } catch {
            // module.contract and state.rs disagree: a build mistake.
            NSLog("KOOMPI Remote: unreadable state: \(error)")
            continuation.finish()
            return
          }
        }
      }
      thread.name = "kr-state"
      thread.qualityOfService = .userInitiated
      thread.start()
    }
  }
}

private final class Flag: @unchecked Sendable {
  private let lock = NSLock()
  private var value = false
  var raised: Bool { lock.withLock { value } }
  func raise() { lock.withLock { value = true } }
}
