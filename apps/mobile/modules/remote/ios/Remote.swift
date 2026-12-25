import ExactAppModules
import UIKit
import UniformTypeIdentifiers

import struct ExactModules.CallContext

final class RemoteModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [
      RemoteScreen.tag: RemoteScreen.factory { _, events in RemoteScreen(events: events) },
      RemotePad.tag: RemotePad.factory { _, events in RemotePad(events: events) },
    ]
  }

  func remoteState(context: CallContext) -> AsyncStream<RemoteState> {
    guard Core.started else { return AsyncStream { $0.finish() } }
    return Core.states()
  }

  func connect(context: CallContext, args: LocalRemote_ConnectArgs) async throws -> String {
    await Core.call("connect", ["address": args.address, "password": args.password])
  }
  func reconnect(context: CallContext, args: LocalRemote_ReconnectArgs) async throws -> String {
    await Core.call("reconnect")
  }
  func trustNewKey(context: CallContext, args: LocalRemote_TrustNewKeyArgs) async throws -> String {
    await Core.call("trustNewKey")
  }
  func submitPassword(context: CallContext, args: LocalRemote_SubmitPasswordArgs) async throws -> String {
    await Core.call("submitPassword", ["password": args.password])
  }
  func disconnect(context: CallContext, args: LocalRemote_DisconnectArgs) async throws -> String {
    await Core.call("disconnect")
  }
  func sendChat(context: CallContext, args: LocalRemote_SendChatArgs) async throws -> String {
    await Core.call("sendChat", ["text": args.text])
  }
  func readChat(context: CallContext, args: LocalRemote_ReadChatArgs) async throws -> String {
    await Core.call("readChat")
  }
  func selectDisplay(context: CallContext, args: LocalRemote_SelectDisplayArgs) async throws -> String {
    await Core.call("selectDisplay", ["index": args.index])
  }
  func pressKeys(context: CallContext, args: LocalRemote_PressKeysArgs) async throws -> String {
    await Core.call("pressKeys", ["keys": args.keys])
  }
  func sendClipboard(context: CallContext, args: LocalRemote_SendClipboardArgs) async throws -> String {
    await Core.call("sendClipboard", ["text": UIPasteboard.general.string ?? ""])
  }
  func cancelTransfer(context: CallContext, args: LocalRemote_CancelTransferArgs) async throws -> String {
    await Core.call("cancelTransfer", ["id": args.id])
  }
  func saveDevice(context: CallContext, args: LocalRemote_SaveDeviceArgs) async throws -> String {
    await Core.call("saveDevice", ["address": args.address, "name": args.name, "favorite": args.favorite])
  }
  func removeDevice(context: CallContext, args: LocalRemote_RemoveDeviceArgs) async throws -> String {
    await Core.call("removeDevice", ["address": args.address])
  }
  func setLanguage(context: CallContext, args: LocalRemote_SetLanguageArgs) async throws -> String {
    await Core.call("setLanguage", ["language": args.language])
  }
  func setDeviceName(context: CallContext, args: LocalRemote_SetDeviceNameArgs) async throws -> String {
    await Core.call("setDeviceName", ["name": args.name])
  }
  func setServer(context: CallContext, args: LocalRemote_SetServerArgs) async throws -> String {
    await Core.call("setServer", ["server": args.server])
  }
  func setClipboardSync(context: CallContext, args: LocalRemote_SetClipboardSyncArgs) async throws -> String {
    await Core.call("setClipboardSync", ["on": args.on])
  }
  func setTrackpad(context: CallContext, args: LocalRemote_SetTrackpadArgs) async throws -> String {
    await Core.call("setTrackpad", ["on": args.on])
  }
  func setQuality(context: CallContext, args: LocalRemote_SetQualityArgs) async throws -> String {
    await Core.call("setQuality", ["quality": args.quality])
  }

  func sendFiles(context: CallContext, args: LocalRemote_SendFilesArgs) async throws -> String {
    let picked = try await pick(context) {
      let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
      picker.allowsMultipleSelection = true
      return picker
    }
    guard !picked.isEmpty else { return "cancelled" }
    // The system empties the picker's own folder when it likes.
    let folder = Core.outgoing.appendingPathComponent(UUID().uuidString)
    let copies = await Task.detached { () -> [String] in
      let files = FileManager.default
      try? files.createDirectory(at: folder, withIntermediateDirectories: true)
      return picked.compactMap { file in
        let copy = folder.appendingPathComponent(file.lastPathComponent)
        return (try? files.moveItem(at: file, to: copy)).map { copy.path }
      }
    }.value
    guard !copies.isEmpty else { return "no_file" }
    return await Core.call("sendFiles", ["paths": copies])
  }

  func saveFile(context: CallContext, args: LocalRemote_SaveFileArgs) async throws -> String {
    let file = await Core.reply("receivedFile", ["id": args.id])
    guard file.error.isEmpty else { return file.error }
    let saved = try await pick(context) {
      UIDocumentPickerViewController(forExporting: [URL(fileURLWithPath: file.text)], asCopy: true)
    }
    return saved.isEmpty ? "cancelled" : ""
  }

  /// Shows a document picker. Empty when it was cancelled.
  private func pick(
    _ context: CallContext, _ make: @escaping @MainActor () -> UIDocumentPickerViewController
  ) async throws -> [URL] {
    try await self.context.present(context) { presenter, reply in
      let picker = make()
      let delegate = Picked { reply.send($0) }
      picker.delegate = delegate
      presenter.present(picker, animated: true)
      // Holding the delegate here keeps it alive as long as the picker.
      return { [weak picker] in
        _ = delegate
        picker?.dismiss(animated: false)
      }
    }
  }
}

private final class Picked: NSObject, UIDocumentPickerDelegate {
  private let done: ([URL]) -> Void
  init(_ done: @escaping ([URL]) -> Void) { self.done = done }
  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    done(urls)
  }
  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) { done([]) }
}
