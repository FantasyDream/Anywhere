// Local macOS adapter for the acceptance executor. Standard output is JSON lines.
import AppKit
import ApplicationServices
import Carbon
import CoreText
import ScreenCaptureKit
import Vision

private struct Blocked: Error {
  let message: String
  init(_ message: String) { self.message = message }
}

private struct Request: Decodable {
  let command: String
  var pid: Int32?
  var executable: String?
  var labels: [String]?
  var identifier: String?
  var expected: String?
  var key: UInt16?
  var modifiers: UInt64?
}

private func attribute<T>(_ node: AXUIElement, _ name: String) throws -> T? {
  var value: CFTypeRef?
  let result = AXUIElementCopyAttributeValue(node, name as CFString, &value)
  switch result {
  case .success: return value as? T
  case .noValue, .attributeUnsupported: return nil
  default: throw Blocked("\(name) unavailable (AX \(result.rawValue))")
  }
}

private func find(
  in root: AXUIElement,
  depth: Int,
  limit: Int = 600,
  matching: (AXUIElement) throws -> Bool
) throws -> [AXUIElement] {
  var remaining = limit
  var matches: [AXUIElement] = []
  func visit(_ node: AXUIElement, at level: Int) throws {
    guard remaining > 0 else { throw Blocked("AX tree exceeded its inspection limit") }
    remaining -= 1
    if try matching(node) { matches.append(node) }
    guard level < depth else { return }
    for child in try attribute(node, kAXChildrenAttribute) as [AXUIElement]? ?? [] {
      try visit(child, at: level + 1)
    }
  }
  try visit(root, at: 0)
  return matches
}

private func press(_ node: AXUIElement) throws {
  let result = AXUIElementPerformAction(node, kAXPressAction as CFString)
  // A menu can enter its tracking loop before returning to the AX caller. Observe
  // the resulting state before deciding whether anything happened.
  guard result == .success || result == .cannotComplete else {
    throw Blocked("AXPress unavailable (AX \(result.rawValue))")
  }
}

private func normalized(_ text: String) -> String {
  text.precomposedStringWithCanonicalMapping.filter { !$0.isWhitespace }
}

private func recognizes(_ expected: String, image: CGImage) throws -> Bool {
  let request = VNRecognizeTextRequest()
  request.recognitionLevel = .accurate
  request.recognitionLanguages = ["en-US"]
  request.usesLanguageCorrection = false
  try VNImageRequestHandler(cgImage: image).perform([request])
  let token = normalized(expected)
  return request.results?.contains {
    guard let candidate = $0.topCandidates(1).first else { return false }
    return candidate.confidence >= 0.5 && normalized(candidate.string) == token
  } ?? false
}

private func calibrationImage() -> CGImage? {
  guard
    let context = CGContext(
      data: nil,
      width: 360,
      height: 88,
      bitsPerComponent: 8,
      bytesPerRow: 0,
      space: CGColorSpaceCreateDeviceRGB(),
      bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
    )
  else { return nil }
  context.setFillColor(gray: 1, alpha: 1)
  context.fill(CGRect(x: 0, y: 0, width: 360, height: 88))
  let font = CTFontCreateWithName("Helvetica" as CFString, 30, nil)
  let text = NSAttributedString(
    string: "qaocr",
    attributes: [.font: font, .foregroundColor: CGColor(gray: 0, alpha: 1)]
  )
  context.textPosition = CGPoint(x: 24, y: 32)
  CTLineDraw(CTLineCreateWithAttributedString(text), context)
  return context.makeImage()
}

private func sessionReady() -> Bool {
  guard let state = CGSessionCopyCurrentDictionary() as? [String: Any] else { return false }
  return (state[kCGSessionOnConsoleKey as String] as? Bool == true)
    && (state["CGSSessionScreenIsLocked"] as? Bool != true)
}

@MainActor
private func runningAnywhere() -> [NSRunningApplication] {
  NSWorkspace.shared.runningApplications.filter {
    $0.bundleIdentifier == "dev.anywhere.launcher"
      || $0.executableURL?.lastPathComponent == "Anywhere"
  }
}

@MainActor
private func appFor(_ request: Request) throws -> NSRunningApplication {
  guard let pid = request.pid, let executable = request.executable,
    let app = NSRunningApplication(processIdentifier: pid), !app.isTerminated,
    app.executableURL?.resolvingSymlinksInPath().path == executable
  else { throw Blocked("The launched PID no longer matches the run executable") }
  return app
}

@MainActor
private func appAX(_ request: Request) throws -> AXUIElement {
  let app = try appFor(request)
  let element = AXUIElementCreateApplication(app.processIdentifier)
  AXUIElementSetMessagingTimeout(element, 0.7)
  return element
}

@MainActor
private func focusedWindow(_ request: Request) throws -> AXUIElement? {
  let app = try appFor(request)
  guard NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier
  else { return nil }
  return try attribute(appAX(request), kAXFocusedWindowAttribute)
}

private func roleIs(_ node: AXUIElement, _ role: String) throws -> Bool {
  try (attribute(node, kAXRoleAttribute) as String?) == role
}

private func menuBar(_ app: AXUIElement) throws -> AXUIElement {
  guard let bar: AXUIElement = try attribute(app, kAXExtrasMenuBarAttribute) else {
    throw Blocked("The target status bar is unavailable through AX")
  }
  return bar
}

private func input(in window: AXUIElement, identifier: String) throws -> AXUIElement? {
  let fields = try find(in: window, depth: 12) {
    try (attribute($0, kAXIdentifierAttribute) as String?) == identifier
  }
  guard fields.count <= 1 else { throw Blocked("The target input AX identifier is ambiguous") }
  return fields.first
}

private func bounds(_ node: AXUIElement) throws -> CGRect? {
  guard let position: AXValue = try attribute(node, kAXPositionAttribute),
    let size: AXValue = try attribute(node, kAXSizeAttribute)
  else { return nil }
  var origin = CGPoint.zero
  var extent = CGSize.zero
  guard AXValueGetValue(position, .cgPoint, &origin), AXValueGetValue(size, .cgSize, &extent)
  else { return nil }
  return CGRect(origin: origin, size: extent)
}

private func near(_ left: CGRect, _ right: CGRect) -> Bool {
  abs(left.minX - right.minX) <= 3 && abs(left.minY - right.minY) <= 3
    && abs(left.width - right.width) <= 3 && abs(left.height - right.height) <= 3
}

private func captureInput(
  window: AXUIElement,
  field: AXUIElement,
  pid: Int32,
  expected: String
) async throws -> Bool {
  guard let outer = try bounds(window), let inner = try bounds(field),
    outer.width > 0, outer.height > 0, inner.width > 0, inner.height > 0
  else { throw Blocked("AX did not provide valid window or input bounds") }
  let content = try await SCShareableContent.excludingDesktopWindows(
    false,
    onScreenWindowsOnly: true
  )
  let candidates = content.windows.filter {
    $0.owningApplication?.processID == pid && near($0.frame, outer)
  }
  guard candidates.count == 1, let target = candidates.first else {
    throw Blocked("No unique onscreen capture window matched the target PID and AX bounds")
  }
  let configuration = SCStreamConfiguration()
  configuration.width = Int(outer.width * 2)
  configuration.height = Int(outer.height * 2)
  configuration.ignoreShadowsSingleWindow = true
  configuration.showsCursor = false
  let image = try await SCScreenshotManager.captureImage(
    contentFilter: SCContentFilter(desktopIndependentWindow: target),
    configuration: configuration
  )
  let sx = CGFloat(image.width) / outer.width
  let sy = CGFloat(image.height) / outer.height
  let region = CGRect(
    x: (inner.minX - outer.minX) * sx,
    y: (inner.minY - outer.minY) * sy,
    width: inner.width * sx,
    height: inner.height * sy
  ).integral.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
  guard !region.isEmpty, let cropped = image.cropping(to: region) else {
    throw Blocked("The input crop is outside the captured window")
  }
  return try recognizes(expected, image: cropped)
}

private func asciiLayout() -> Bool {
  guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
    let property = TISGetInputSourceProperty(source, kTISPropertyInputSourceID)
  else { return false }
  let id = Unmanaged<CFString>.fromOpaque(property).takeUnretainedValue() as String
  return id == "com.apple.keylayout.ABC" || id == "com.apple.keylayout.US"
}

private func keyPress(code: UInt16, modifiers: UInt64) throws {
  guard CGPreflightPostEventAccess(), let source = CGEventSource(stateID: .hidSystemState),
    let down = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true),
    let up = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: false)
  else { throw Blocked("CoreGraphics could not create or post keyboard events") }
  down.flags = CGEventFlags(rawValue: modifiers)
  up.flags = down.flags
  down.post(tap: .cghidEventTap)
  up.post(tap: .cghidEventTap)
}

@MainActor
private func execute(_ request: Request) async throws -> [String: Any] {
  switch request.command {
  case "doctor":
    return [
      "interactive": sessionReady(), "accessibility": AXIsProcessTrusted(),
      "screen_capture": CGPreflightScreenCaptureAccess(),
      "post_events": CGPreflightPostEventAccess(), "ascii_layout": asciiLayout(),
      "existing_pids": runningAnywhere().map(\.processIdentifier),
    ]
  case "calibrate":
    guard let image = calibrationImage(), try recognizes("qaocr", image: image),
      try !recognizes("qaocrx", image: image)
    else { throw Blocked("Vision did not correctly match the synthetic calibration image") }
    return [:]
  case "running":
    let applications = runningAnywhere()
    return [
      "pids": applications.map(\.processIdentifier),
      "target_pids": applications.filter {
        $0.executableURL?.resolvingSymlinksInPath().path == request.executable
      }.map(\.processIdentifier),
    ]
  case "terminate":
    return ["requested": try appFor(request).terminate()]
  default: break
  }

  guard sessionReady(), AXIsProcessTrusted() else {
    throw Blocked("The interactive desktop or AX authorization has become unavailable")
  }

  switch request.command {
  case "open-status":
    let bar = try menuBar(appAX(request))
    let items = try find(in: bar, depth: 2) { try roleIs($0, kAXMenuBarItemRole) }
    guard items.count == 1, let item = items.first else {
      throw Blocked("The Anywhere status item could not be uniquely located")
    }
    try press(item)
  case "cancel-status":
    let bar = try menuBar(appAX(request))
    let menus = try find(in: bar, depth: 3) { try roleIs($0, kAXMenuRole) }
    if menus.count == 1, let menu = menus.first {
      _ = AXUIElementPerformAction(menu, kAXCancelAction as CFString)
    }
  case "pick-status":
    let bar = try menuBar(appAX(request))
    let labels = request.labels ?? []
    let items = try find(in: bar, depth: 4) {
      guard try roleIs($0, kAXMenuItemRole),
        let title: String = try attribute($0, kAXTitleAttribute)
      else { return false }
      return labels.contains { title == $0 || title.hasPrefix($0 + "  ") }
    }
    guard items.count <= 1 else { throw Blocked("The requested status menu item is ambiguous") }
    guard let item = items.first else { return ["pressed": false] }
    try press(item)
    return ["pressed": true]
  case "settings-category":
    guard let window = try focusedWindow(request) else {
      return ["found": false, "selected": false]
    }
    let labels = request.labels ?? []
    let matches = try find(in: window, depth: 12) { node in
      guard try roleIs(node, kAXButtonRole) else { return false }
      for name in [kAXTitleAttribute, kAXDescriptionAttribute] {
        if let label: String = try attribute(node, name), labels.contains(label) { return true }
      }
      return false
    }
    guard matches.count <= 1 else { throw Blocked("The settings category AX label is ambiguous") }
    guard let category = matches.first else { return ["found": false, "selected": false] }
    let selected: Bool? = try attribute(category, kAXSelectedAttribute)
    if request.expected == "press" { try press(category) }
    return ["found": true, "selected": selected == true, "readable": selected != nil]
  case "read-input", "type-key", "ocr-input":
    guard let identifier = request.identifier, let expected = request.expected else {
      throw Blocked("The request is missing its input selector or expected text")
    }
    guard let window = try focusedWindow(request),
      let field = try input(in: window, identifier: identifier)
    else { return ["present": false, "focused": false, "matches": false] }
    let app = try appAX(request)
    let focused: AXUIElement? = try attribute(app, kAXFocusedUIElementAttribute)
    let reportsFocus: Bool? = try attribute(field, kAXFocusedAttribute)
    let fieldFocused = focused.map { CFEqual($0, field) } == true || reportsFocus == true
    let value: String? = try attribute(field, kAXValueAttribute)
    if request.command == "type-key" {
      guard fieldFocused, let key = request.key, value == expected, asciiLayout(),
        let current = try focusedWindow(request), CFEqual(window, current)
      else {
        throw Blocked("Input focus, previous value or keyboard layout changed before injection")
      }
      try keyPress(code: key, modifiers: request.modifiers ?? 0)
      return ["sent": true]
    }
    if request.command == "ocr-input" {
      guard fieldFocused, value == expected, CGPreflightScreenCaptureAccess(),
        let pid = request.pid
      else { throw Blocked("The OCR input target is no longer observable") }
      let matched = try await captureInput(
        window: window,
        field: field,
        pid: pid,
        expected: expected
      )
      guard let current = try focusedWindow(request), CFEqual(window, current),
        (try attribute(field, kAXValueAttribute) as String?) == expected
      else { throw Blocked("The input surface changed during capture") }
      return ["matches": matched]
    }
    return [
      "present": true, "focused": fieldFocused, "matches": value == expected,
      "readable": value != nil,
    ]
  case "global-key":
    let app = try appFor(request)
    guard runningAnywhere().map(\.processIdentifier) == [app.processIdentifier] else {
      throw Blocked("Another Anywhere process appeared before global hotkey injection")
    }
    guard let key = request.key else { throw Blocked("A virtual key code is required") }
    try keyPress(code: key, modifiers: request.modifiers ?? 0)
  default:
    throw Blocked("Unknown desktop adapter command")
  }
  return [:]
}

@main
struct MacDesktop {
  @MainActor
  static func main() async {
    let decoder = JSONDecoder()
    while let line = readLine() {
      let response: [String: Any]
      do {
        let request = try decoder.decode(Request.self, from: Data(line.utf8))
        response = ["ok": true, "value": try await execute(request)]
      } catch let error as Blocked {
        response = ["ok": false, "reason": error.message]
      } catch {
        response = ["ok": false, "reason": String(describing: error)]
      }
      do {
        var json = try JSONSerialization.data(withJSONObject: response, options: [.sortedKeys])
        json.append(10)
        try FileHandle.standardOutput.write(contentsOf: json)
      } catch { return }
    }
  }
}
