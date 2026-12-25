import ExactAppModules
import KrMobile
import UIKit

/// The remote computer's screen. The core decides where the picture sits and
/// what touches mean (crates/kr-mobile/src/touch.rs); this draws and forwards.
final class RemoteScreen: LocalRemote_RemoteScreen {
  private let screen = ScreenView()
  private var last: Props?
  override var view: UIView { screen }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    screen.onTap = { [weak self] in try? self?.emitTapped() }
    screen.onKeyboardClosed = { [weak self] in try? self?.emitKeyboardClosed() }
    screen.onModifiersUsed = { [weak self] in try? self?.emitModifiersUsed() }
  }

  override func update(_ props: Props) {
    screen.control = props.control
    screen.modifiers = props.modifiers
    screen.accessibilityLabel = props.label
    // Only a change counts: the view may have closed the keyboard since.
    if props.keyboard != last?.keyboard ?? false { screen.showKeyboard(props.keyboard) }
    if let last, props.fit != last.fit { kr_show_all() }
    last = props
  }

  override func destroy() {
    screen.stop()
  }
}

/// The trackpad below the picture.
final class RemotePad: LocalRemote_RemotePad {
  private let pad = PadView()
  override var view: UIView { pad }

  override func update(_ props: Props) { pad.accessibilityLabel = props.label }
  override func destroy() { pad.leave() }
}

/// Hands touches to the core, in the view's points.
@MainActor private func forward(
  _ touches: Set<UITouch>, _ phase: Int32, in view: UIView, to send: (Int32, Int64, Float, Float, Double) -> Void
) {
  for touch in touches {
    let at = touch.location(in: view)
    send(phase, Int64(ObjectIdentifier(touch).hashValue), Float(at.x), Float(at.y), touch.timestamp * 1000)
  }
}

final class PadView: UIView {
  override init(frame: CGRect) {
    super.init(frame: frame)
    isMultipleTouchEnabled = true
    isOpaque = false
    isAccessibilityElement = true
    accessibilityTraits = .allowsDirectInteraction
    // A dot every 18 points says "surface" without drawing attention.
    let side = 18.0
    let dots = UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { context in
      UIColor(white: 1, alpha: 0.13).setFill()
      context.cgContext.fillEllipse(in: CGRect(x: side / 2 - 1, y: side / 2 - 1, width: 2, height: 2))
    }
    backgroundColor = UIColor(patternImage: dots)
  }

  required init?(coder: NSCoder) { nil }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    forward(touches, 0, in: self, to: kr_pad)
  }
  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    forward(touches, 1, in: self, to: kr_pad)
  }
  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    forward(touches, 2, in: self, to: kr_pad)
  }
  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
    forward(touches, 3, in: self, to: kr_pad)
  }

  override func willMove(toWindow window: UIWindow?) {
    super.willMove(toWindow: window)
    if window == nil { leave() }
  }

  /// A drag must not go on when the pad goes away.
  func leave() { kr_pad(3, 0, 0, 0, CACurrentMediaTime() * 1000) }
}

/// Pixels per tile side: `TILE` in crates/kr-mobile/src/video.rs.
private let tileSide = 512
private let tileBytes = tileSide * tileSide * 4

final class ScreenView: UIView, UIKeyInput {
  var onTap: () -> Void = {}
  var onKeyboardClosed: () -> Void = {}
  var onModifiersUsed: () -> Void = {}
  var modifiers = ""
  var control = false {
    didSet {
      if control && !oldValue { listen() }
      if !control && oldValue { hideKeyboard(); _ = resignFirstResponder() }
    }
  }

  private let picture = CALayer()
  private let pointer = CAShapeLayer()
  private var tiles = [CALayer]()
  private var seen = [UInt64]()
  private var frameInfo = KrFrame()
  private var drawnGeneration: UInt64 = 0
  private var loading = false
  private let loader = DispatchQueue(label: "org.koompi.remote.tiles", qos: .userInteractive)
  private var link: CADisplayLink?
  private var typing = false
  private let hold = UIImpactFeedbackGenerator(style: .medium)
  private let click = UIImpactFeedbackGenerator(style: .light)
  /// Keys held on a hardware keyboard.
  private var held = Set<String>()
  /// Keys that were sent as part of a chord: nothing to release.
  private var chords = Set<String>()

  override init(frame: CGRect) {
    super.init(frame: frame)
    isMultipleTouchEnabled = true
    clipsToBounds = true
    isAccessibilityElement = true
    accessibilityTraits = .allowsDirectInteraction
    picture.anchorPoint = .zero
    layer.addSublayer(picture)
    // The usual arrow, 12 by 19 points, its tip at the origin.
    let arrow = UIBezierPath()
    arrow.move(to: .zero)
    for (x, y) in [(0.0, 16.5), (3.8, 13.0), (6.3, 18.8), (8.8, 17.7), (6.4, 12.1), (11.6, 12.1)] {
      arrow.addLine(to: CGPoint(x: x, y: y))
    }
    arrow.close()
    pointer.path = arrow.cgPath
    pointer.fillColor = UIColor.white.cgColor
    pointer.strokeColor = UIColor.black.cgColor
    pointer.lineWidth = 1
    pointer.lineJoin = .round
    pointer.isHidden = true
    layer.addSublayer(pointer)
    NotificationCenter.default.addObserver(
      self, selector: #selector(leave), name: UIApplication.willResignActiveNotification, object: nil)
    NotificationCenter.default.addObserver(
      self, selector: #selector(keyboardMoved), name: UIResponder.keyboardDidHideNotification, object: nil)
  }

  required init?(coder: NSCoder) { nil }

  // MARK: Drawing

  override func didMoveToWindow() {
    super.didMoveToWindow()
    link?.invalidate()
    link = nil
    UIApplication.shared.isIdleTimerDisabled = window != nil
    guard window != nil else { return leave() }
    let link = CADisplayLink(target: Ticker(self), selector: #selector(Ticker.tick))
    link.add(to: .main, forMode: .common)
    self.link = link
    if control { listen() }
  }

  func stop() {
    link?.invalidate()
    link = nil
    leave()
    UIApplication.shared.isIdleTimerDisabled = false
  }

  /// Breaks the cycle between the display link and the view.
  private final class Ticker: NSObject {
    weak var view: ScreenView?
    init(_ view: ScreenView) { self.view = view }
    @objc func tick() { view?.draw() }
  }

  private func draw() {
    var now = KrFrame()
    let size = bounds.size
    let live = kr_frame(Float(size.width), Float(size.height), CACurrentMediaTime() * 1000, &now)
    let old = frameInfo
    frameInfo = now
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    guard live, now.width > 0 else {
      picture.isHidden = true
      pointer.isHidden = true
      return
    }
    if now.epoch != old.epoch || now.width != old.width || now.height != old.height { rebuild() }
    let place = now.layout
    let scale = CGFloat(place.scale)
    picture.isHidden = false
    picture.setAffineTransform(
      CGAffineTransform(a: scale, b: 0, c: 0, d: scale, tx: CGFloat(place.x), ty: CGFloat(place.y)))
    pointer.isHidden = !place.pointer_visible
    pointer.position = CGPoint(x: CGFloat(place.pointer_x), y: CGFloat(place.pointer_y))
    // A new session starts the counters over: only growth counts.
    if place.holds > old.layout.holds { hold.impactOccurred() }
    if place.clicks > old.layout.clicks { click.impactOccurred() }
    if place.taps > old.layout.taps { onTap() }
    if now.generation != drawnGeneration && !loading { load() }
  }

  /// Another session or display: new tiles.
  private func rebuild() {
    tiles.forEach { $0.removeFromSuperlayer() }
    let (width, height) = (Int(frameInfo.width), Int(frameInfo.height))
    let columns = (width + tileSide - 1) / tileSide
    let rows = (height + tileSide - 1) / tileSide
    tiles = (0..<columns * rows).map { index in
      let tile = CALayer()
      let (x, y) = (index % columns * tileSide, index / columns * tileSide)
      tile.frame = CGRect(x: x, y: y, width: min(tileSide, width - x), height: min(tileSide, height - y))
      // A big screen on a small one: average pixels instead of skipping them.
      tile.minificationFilter = .trilinear
      tile.isOpaque = true
      picture.addSublayer(tile)
      return tile
    }
    seen = Array(repeating: 0, count: tiles.count)
    drawnGeneration = 0
  }

  /// Copies the changed tiles off the main thread, then shows them together.
  private func load() {
    loading = true
    let (info, versions) = (frameInfo, seen)
    let sizes = tiles.map { (Int($0.bounds.width), Int($0.bounds.height)) }
    loader.async { [weak self] in
      var fresh = [(index: Int, version: UInt64, image: CGImage)]()
      for (index, size) in sizes.enumerated() {
        guard let (version, image) = tileImage(info.epoch, index, versions[index], size) else { continue }
        fresh.append((index, version, image))
      }
      let loaded = fresh
      DispatchQueue.main.async {
        guard let self else { return }
        self.loading = false
        guard info.epoch == self.frameInfo.epoch, sizes.count == self.tiles.count,
          info.width == self.frameInfo.width, info.height == self.frameInfo.height
        else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for tile in loaded {
          self.tiles[tile.index].contents = tile.image
          self.seen[tile.index] = tile.version
        }
        CATransaction.commit()
        self.drawnGeneration = info.generation
      }
    }
  }

  // MARK: Touches

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    if control { listen() }
    forward(touches, 0, in: self, to: kr_touch)
  }
  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    forward(touches, 1, in: self, to: kr_touch)
  }
  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    forward(touches, 2, in: self, to: kr_touch)
  }
  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
    forward(touches, 3, in: self, to: kr_touch)
  }

  /// Nothing may stay pressed on the computer when this app stops listening.
  @objc private func leave() {
    held.removeAll()
    kr_touch(3, 0, 0, 0, CACurrentMediaTime() * 1000)
    kr_release_all()
  }

  // MARK: Keyboard

  // The view listens for a hardware keyboard all the time; an empty input view
  // keeps the on-screen one away until it's asked for.
  private let noKeyboard = UIView()
  override var inputView: UIView? { typing ? nil : noKeyboard }
  override var canBecomeFirstResponder: Bool { control }

  private func listen() {
    if window != nil && !isFirstResponder { _ = becomeFirstResponder() }
  }

  func showKeyboard(_ show: Bool) {
    guard show else { return hideKeyboard() }
    guard control, !typing else { return }
    typing = true
    listen()
    reloadInputViews()
  }

  private func hideKeyboard() {
    guard typing else { return }
    typing = false
    reloadInputViews()
    onKeyboardClosed()
  }

  /// The person closed it with the keyboard's own key.
  @objc private func keyboardMoved() { hideKeyboard() }

  override func resignFirstResponder() -> Bool {
    let resigned = super.resignFirstResponder()
    if resigned {
      leave()
      if typing {
        typing = false
        onKeyboardClosed()
      }
    }
    return resigned
  }

  let hasText = true
  var autocorrectionType: UITextAutocorrectionType = .no
  var autocapitalizationType: UITextAutocapitalizationType = .none
  var spellCheckingType: UITextSpellCheckingType = .no
  var smartQuotesType: UITextSmartQuotesType = .no
  var smartDashesType: UITextSmartDashesType = .no
  var smartInsertDeleteType: UITextSmartInsertDeleteType = .no

  func insertText(_ text: String) {
    kr_type(text, modifiers)
    if !modifiers.isEmpty { onModifiersUsed() }
  }

  func deleteBackward() {
    if !modifiers.isEmpty { return chord("Backspace") }
    kr_key("Backspace", true)
    kr_key("Backspace", false)
  }

  /// With keys held on the key bar, a key is a whole chord.
  private func chord(_ code: String) {
    Core.press("\(modifiers)+\(code)")
    onModifiersUsed()
  }

  override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    pass(presses, true) { super.pressesBegan($0, with: event) }
  }
  override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    pass(presses, false) { super.pressesEnded($0, with: event) }
  }
  override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    pass(presses, false) { super.pressesCancelled($0, with: event) }
  }

  private func pass(_ presses: Set<UIPress>, _ down: Bool, _ rest: (Set<UIPress>) -> Void) {
    var others = Set<UIPress>()
    for press in presses {
      guard control, let key = press.key, let code = keyCodes[key.keyCode] else {
        others.insert(press)
        continue
      }
      let modifier = ["Control", "Shift", "Alt", "Meta"].contains { code.hasPrefix($0) }
      if down && !modifiers.isEmpty && !modifier {
        chords.insert(code)
        chord(code)
        continue
      }
      if !down && chords.remove(code) != nil { continue }
      if down { held.insert(code) } else { held.remove(code) }
      kr_key(code, down)
      // While Command is down the system doesn't report other keys going up.
      if !down && code.hasPrefix("Meta") {
        for stuck in held where !stuck.hasPrefix("Meta") { kr_key(stuck, false) }
        held = held.filter { $0.hasPrefix("Meta") }
      }
    }
    if !others.isEmpty { rest(others) }
  }
}

/// One tile as an image, or nil if it hasn't changed since `seen`.
private func tileImage(_ epoch: UInt32, _ index: Int, _ seen: UInt64, _ size: (Int, Int)) -> (UInt64, CGImage)? {
  let length = size.0 * size.1 * 4
  guard length > 0, length <= tileBytes, let pixels = malloc(length) else { return nil }
  let version = kr_screen_tile(
    epoch, UInt32(index), seen, pixels.assumingMemoryBound(to: UInt8.self), length)
  guard version != 0,
    let data = CGDataProvider(
      dataInfo: nil, data: pixels, size: length, releaseData: { _, data, _ in free(UnsafeMutableRawPointer(mutating: data)) })
  else {
    free(pixels)
    return nil
  }
  let layout = CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue)
  return CGImage(
    width: size.0, height: size.1, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: size.0 * 4,
    space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: layout, provider: data, decode: nil,
    shouldInterpolate: true, intent: .defaultIntent
  ).map { (version, $0) }
}
