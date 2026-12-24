// Local macOS adapter for the acceptance executor. Standard output is JSON lines.
import AppKit
import ApplicationServices
import Carbon
import CoreText
import Darwin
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
  var button: String?
  var count: Int?
  var role: String?
  var index: Int?
  var delta: Int32?
}

private func attribute<T>(_ node: AXUIElement, _ name: String) throws -> T? {
  var value: CFTypeRef?
  var result = AXUIElementCopyAttributeValue(node, name as CFString, &value)
  var attempts = 0
  while result == .cannotComplete && attempts < 6 {
    usleep(30_000)
    value = nil
    result = AXUIElementCopyAttributeValue(node, name as CFString, &value)
    attempts += 1
  }
  switch result {
  case .success: return value as? T
  case .noValue, .attributeUnsupported: return nil
  default: throw Blocked("\(name) unavailable (AX \(result.rawValue))")
  }
}

private func find(
  in root: AXUIElement,
  depth: Int,
  limit: Int = 4000,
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
  let count = proc_listallpids(nil, 0)
  guard count > 0 else { return [] }
  var pids = [pid_t](repeating: 0, count: Int(count) + 64)
  let filled = proc_listallpids(
    &pids,
    Int32(pids.count * MemoryLayout<pid_t>.size)
  )
  guard filled > 0 else { return [] }
  return pids.prefix(Int(filled)).compactMap { pid in
    guard pid > 0, let application = NSRunningApplication(processIdentifier: pid),
      !application.isTerminated
    else { return nil }
    guard
      application.bundleIdentifier == "dev.anywhere.launcher"
        || application.executableURL?.lastPathComponent == "Anywhere"
    else { return nil }
    return application
  }
}

@MainActor
private func appFor(_ request: Request) throws -> NSRunningApplication {
  guard let pid = request.pid, let executable = request.executable else {
    throw Blocked("The request is missing the run process identity")
  }
  var actual = "missing"
  for _ in 0..<10 {
    if let app = NSRunningApplication(processIdentifier: pid), !app.isTerminated {
      actual = app.executableURL?.resolvingSymlinksInPath().path ?? "nil"
      if actual == executable { return app }
    }
    usleep(50_000)
  }
  throw Blocked(
    "The launched PID no longer matches the run executable: \(actual) != \(executable)"
  )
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
  _ = try appFor(request)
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
  if let field = fields.first { return field }
  guard identifier == "launcher-search-input" else { return nil }
  let textFields = try find(in: window, depth: 12) {
    try roleIs($0, kAXTextFieldRole)
  }
  guard textFields.count <= 1 else {
    throw Blocked("The launcher search AX text field is ambiguous")
  }
  return textFields.first
}

private func valueString(_ node: AXUIElement) -> String? {
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(node, kAXValueAttribute as CFString, &value) == .success,
    let value
  else { return nil }
  if let text = value as? String { return text }
  if let number = value as? NSNumber { return number.stringValue }
  return nil
}

private func control(
  in window: AXUIElement,
  identifier: String?,
  labels: [String],
  roles: Set<String>,
  index: Int?
) throws -> AXUIElement? {
  if let identifier {
    let byID = try find(in: window, depth: 12) {
      try (attribute($0, kAXIdentifierAttribute) as String?) == identifier
    }
    if byID.count > 1 { throw Blocked("The target AX identifier is ambiguous") }
    if let node = byID.first { return node }
    guard identifier == "launcher-search-input" else { return nil }
    let fields = try find(in: window, depth: 12) {
      try roleIs($0, kAXTextFieldRole)
    }
    guard fields.count <= 1 else {
      throw Blocked("The launcher search AX text field is ambiguous")
    }
    return fields.first
  }
  let matches = try find(in: window, depth: 12) { node in
    guard let role: String = try attribute(node, kAXRoleAttribute), roles.contains(role)
    else { return false }
    if labels.isEmpty { return true }
    for name in [kAXTitleAttribute, kAXDescriptionAttribute, "AXPlaceholderValue"] {
      if let label: String = try attribute(node, name), labels.contains(label) { return true }
    }
    if role == kAXStaticTextRole, let value = valueString(node), labels.contains(value) {
      return true
    }
    return false
  }
  if let index { return matches.indices.contains(index) ? matches[index] : nil }
  if matches.count == 1 { return matches.first }
  if matches.isEmpty { return nil }
  throw Blocked("The requested AX control is ambiguous (\(matches.count) matches)")
}

private func typeUnicode(_ text: String) throws {
  guard CGPreflightPostEventAccess(), let source = CGEventSource(stateID: .hidSystemState) else {
    throw Blocked("CoreGraphics could not create keyboard events")
  }
  for character in text {
    var units = Array(String(character).utf16)
    guard
      let down = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: true),
      let up = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: false)
    else { throw Blocked("CoreGraphics could not create text events") }
    down.keyboardSetUnicodeString(stringLength: units.count, unicodeString: &units)
    up.keyboardSetUnicodeString(stringLength: units.count, unicodeString: &units)
    down.post(tap: .cghidEventTap)
    usleep(15_000)
    up.post(tap: .cghidEventTap)
    usleep(15_000)
  }
}

private func currentInputSourceID() -> String? {
  guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
    let property = TISGetInputSourceProperty(source, kTISPropertyInputSourceID)
  else { return nil }
  return Unmanaged<CFString>.fromOpaque(property).takeUnretainedValue() as String
}

private func selectInputSource(_ identifier: String) -> Bool {
  guard
    let list = TISCreateInputSourceList(nil, false)?.takeRetainedValue() as? [TISInputSource]
  else { return false }
  for source in list {
    guard let property = TISGetInputSourceProperty(source, kTISPropertyInputSourceID) else {
      continue
    }
    let id = Unmanaged<CFString>.fromOpaque(property).takeUnretainedValue() as String
    if id == identifier { return TISSelectInputSource(source) == noErr }
  }
  return false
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

private func captureWindow(pid: Int32, outer: CGRect) async throws -> CGImage {
  guard outer.width > 0, outer.height > 0 else {
    throw Blocked("AX did not provide valid window bounds")
  }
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
  return try await SCScreenshotManager.captureImage(
    contentFilter: SCContentFilter(desktopIndependentWindow: target),
    configuration: configuration
  )
}

private func recognizeText(image: CGImage) throws -> String {
  let request = VNRecognizeTextRequest()
  request.recognitionLevel = .accurate
  request.recognitionLanguages = ["zh-Hans", "en-US"]
  request.usesLanguageCorrection = false
  try VNImageRequestHandler(cgImage: image).perform([request])
  return request.results?.compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
    ?? ""
}

private func foldOCR(_ text: String) -> String {
  text.lowercased().filter { !$0.isWhitespace }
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

private func click(at point: CGPoint, rightButton: Bool, count: Int) throws {
  guard CGPreflightPostEventAccess(), let source = CGEventSource(stateID: .hidSystemState)
  else { throw Blocked("CoreGraphics could not create or post mouse events") }
  let moveType: CGEventType = .mouseMoved
  let downType: CGEventType = rightButton ? .rightMouseDown : .leftMouseDown
  let upType: CGEventType = rightButton ? .rightMouseUp : .leftMouseUp
  let button: CGMouseButton = rightButton ? .right : .left
  guard
    let move = CGEvent(
      mouseEventSource: source,
      mouseType: moveType,
      mouseCursorPosition: point,
      mouseButton: button
    ),
    let down = CGEvent(
      mouseEventSource: source,
      mouseType: downType,
      mouseCursorPosition: point,
      mouseButton: button
    ),
    let up = CGEvent(
      mouseEventSource: source,
      mouseType: upType,
      mouseCursorPosition: point,
      mouseButton: button
    )
  else { throw Blocked("CoreGraphics could not construct mouse events") }
  move.post(tap: .cghidEventTap)
  for index in 1...max(1, count) {
    down.setIntegerValueField(.mouseEventClickState, value: Int64(index))
    up.setIntegerValueField(.mouseEventClickState, value: Int64(index))
    down.post(tap: .cghidEventTap)
    usleep(50_000)
    up.post(tap: .cghidEventTap)
  }
}

private func scroll(at point: CGPoint, delta: Int32) throws {
  guard CGPreflightPostEventAccess(), let source = CGEventSource(stateID: .hidSystemState) else {
    throw Blocked("CoreGraphics could not create scroll events")
  }
  if let move = CGEvent(
    mouseEventSource: source,
    mouseType: .mouseMoved,
    mouseCursorPosition: point,
    mouseButton: .left
  ) {
    move.post(tap: .cghidEventTap)
  }
  usleep(30_000)
  guard
    let event = CGEvent(
      scrollWheelEvent2Source: source,
      units: .pixel,
      wheelCount: 1,
      wheel1: delta,
      wheel2: 0,
      wheel3: 0
    )
  else { throw Blocked("CoreGraphics could not construct scroll event") }
  event.location = point
  event.post(tap: .cghidEventTap)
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
  case "activate":
    let application = try appFor(request)
    return ["activated": application.activate(options: [.activateAllWindows])]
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
  case "click-button", "click-control":
    guard let window = try focusedWindow(request) else {
      return ["clicked": false]
    }
    let labels = request.labels ?? []
    let role = request.role ?? kAXButtonRole
    let matches = try find(in: window, depth: 12) { node in
      guard try roleIs(node, role) else { return false }
      for name in [kAXTitleAttribute, kAXDescriptionAttribute] {
        if let label: String = try attribute(node, name), labels.contains(label) { return true }
      }
      if role == kAXStaticTextRole, let value = valueString(node), labels.contains(value) {
        return true
      }
      return false
    }
    let selected: AXUIElement?
    if let index = request.index, matches.indices.contains(index) {
      selected = matches[index]
    } else if matches.count == 1 {
      selected = matches.first
    } else {
      selected = nil
    }
    guard let button = selected, let frame = try bounds(button) else {
      throw Blocked("The requested AX button is ambiguous or has no bounds")
    }
    try click(
      at: CGPoint(x: frame.midX, y: frame.midY),
      rightButton: request.button == "right",
      count: request.count ?? 1
    )
    return ["clicked": true]
  case "settings-category":
    guard let window = try focusedWindow(request) else {
      return ["found": false, "selected": false]
    }
    let labels = request.labels ?? []
    let matches: [AXUIElement]
    do {
      matches = try find(in: window, depth: 12) { node in
        guard try roleIs(node, kAXButtonRole) else { return false }
        for name in [kAXTitleAttribute, kAXDescriptionAttribute] {
          if let label: String = try attribute(node, name), labels.contains(label) { return true }
        }
        return false
      }
    } catch {
      return ["found": false, "selected": false]
    }
    guard matches.count <= 1 else { throw Blocked("The settings category AX label is ambiguous") }
    guard let category = matches.first else { return ["found": false, "selected": false] }
    let selected: Bool? = try attribute(category, kAXSelectedAttribute)
    if request.expected == "press" { try press(category) }
    return ["found": true, "selected": selected == true, "readable": selected != nil]
  case "has-control":
    guard let window = try focusedWindow(request), let labels = request.labels else {
      return ["present": false, "count": 0]
    }
    let roles: Set<String> = [
      kAXButtonRole, kAXCheckBoxRole, kAXRadioButtonRole, kAXPopUpButtonRole,
      kAXTextFieldRole,
    ]
    let matches: [AXUIElement]
    do {
      matches = try find(in: window, depth: 12) { node in
        guard let role: String = try attribute(node, kAXRoleAttribute), roles.contains(role)
        else { return false }
        for name in [kAXTitleAttribute, kAXDescriptionAttribute] {
          if let label: String = try attribute(node, name), labels.contains(label) { return true }
        }
        return false
      }
    } catch {
      return ["present": false, "count": 0]
    }
    return ["present": !matches.isEmpty, "count": matches.count]
  case "has-text":
    guard let expected = request.expected, !expected.isEmpty,
      let window = try focusedWindow(request)
    else { return ["present": false, "count": 0] }
    let matches: [AXUIElement]
    do {
      matches = try find(in: window, depth: 12) { node in
        for name in [
          kAXValueAttribute, kAXTitleAttribute, kAXDescriptionAttribute, kAXHelpAttribute,
          "AXPlaceholderValue",
        ] {
          if let text: String = try attribute(node, name), text.contains(expected) {
            return true
          }
        }
        return false
      }
    } catch {
      return ["present": false, "count": 0]
    }
    return ["present": !matches.isEmpty, "count": matches.count]
  case "press-control":
    guard let window = try focusedWindow(request) else {
      return ["found": false, "pressed": false]
    }
    let roles: Set<String> =
      request.role.map { [$0] } ?? [
        kAXButtonRole, kAXCheckBoxRole, kAXRadioButtonRole, kAXPopUpButtonRole,
      ]
    guard
      let node = try control(
        in: window,
        identifier: request.identifier,
        labels: request.labels ?? [],
        roles: roles,
        index: request.index
      )
    else { return ["found": false, "pressed": false] }
    try press(node)
    return ["found": true, "pressed": true]
  case "reveal-control":
    guard let window = try focusedWindow(request) else {
      return ["found": false, "visible": false]
    }
    let roles: Set<String> =
      request.role.map { [$0] } ?? [
        kAXButtonRole, kAXCheckBoxRole, kAXRadioButtonRole, kAXPopUpButtonRole,
      ]
    for _ in 0..<16 {
      guard
        let node = try control(
          in: window,
          identifier: request.identifier,
          labels: request.labels ?? [],
          roles: roles,
          index: request.index
        )
      else { return ["found": false, "visible": false] }
      guard let windowFrame = try bounds(window), let nodeFrame = try bounds(node) else {
        return ["found": true, "visible": false]
      }
      let point = CGPoint(x: nodeFrame.midX, y: nodeFrame.midY)
      if windowFrame.insetBy(dx: 4, dy: 4).contains(point) {
        return ["found": true, "visible": true]
      }
      let delta: Int32 = point.y > windowFrame.midY ? -140 : 140
      try scroll(at: CGPoint(x: windowFrame.midX, y: windowFrame.midY), delta: delta)
      usleep(120_000)
    }
    return ["found": true, "visible": false]
  case "control-value":
    guard let window = try focusedWindow(request) else {
      return ["present": false, "readable": false]
    }
    let roles: Set<String> =
      request.role.map { [$0] } ?? [
        kAXButtonRole, kAXCheckBoxRole, kAXRadioButtonRole, kAXPopUpButtonRole,
        kAXTextFieldRole, kAXTextAreaRole,
      ]
    guard
      let node = try control(
        in: window,
        identifier: request.identifier,
        labels: request.labels ?? [],
        roles: roles,
        index: request.index
      )
    else { return ["present": false, "readable": false] }
    let value = valueString(node)
    let enabled: Bool? = try attribute(node, kAXEnabledAttribute)
    let focused: Bool? = try attribute(node, kAXFocusedAttribute)
    return [
      "present": true,
      "value": value ?? "",
      "readable": value != nil,
      "enabled": enabled ?? true,
      "focused": focused ?? false,
    ]
  case "set-value":
    guard let expected = request.expected else {
      throw Blocked("set-value requires a value")
    }
    guard let window = try focusedWindow(request) else {
      return ["present": false, "set": false]
    }
    let roles: Set<String> =
      request.role.map { [$0] } ?? [kAXTextFieldRole, kAXTextAreaRole, kAXComboBoxRole]
    guard
      let node = try control(
        in: window,
        identifier: request.identifier,
        labels: request.labels ?? [],
        roles: roles,
        index: request.index
      )
    else { return ["present": false, "set": false] }
    let result = AXUIElementSetAttributeValue(
      node,
      kAXValueAttribute as CFString,
      expected as CFString
    )
    return [
      "present": true,
      "set": result == .success,
      "error": result == .success ? 0 : Int(result.rawValue),
      "value": valueString(node) ?? "",
    ]
  case "type-text":
    guard let expected = request.expected else {
      throw Blocked("type-text requires text")
    }
    if request.identifier != nil || request.labels != nil || request.role != nil
      || request.index != nil
    {
      guard let window = try focusedWindow(request) else {
        return ["present": false, "typed": false]
      }
      let roles: Set<String> =
        request.role.map { [$0] } ?? [
          kAXTextFieldRole, kAXTextAreaRole, kAXComboBoxRole,
        ]
      guard
        let node = try control(
          in: window,
          identifier: request.identifier,
          labels: request.labels ?? [],
          roles: roles,
          index: request.index
        )
      else { return ["present": false, "typed": false] }
      guard let frame = try bounds(node) else {
        throw Blocked("The text target has no AX bounds")
      }
      try click(at: CGPoint(x: frame.midX, y: frame.midY), rightButton: false, count: 1)
      usleep(80_000)
    }
    try typeUnicode(expected)
    return ["typed": true]
  case "key":
    _ = try appFor(request)
    guard let key = request.key else { throw Blocked("A virtual key code is required") }
    try keyPress(code: key, modifiers: request.modifiers ?? 0)
  case "scroll":
    guard let delta = request.delta else { throw Blocked("scroll requires delta") }
    guard let window = try focusedWindow(request), let frame = try bounds(window) else {
      throw Blocked("The target window has no bounds for scrolling")
    }
    try scroll(at: CGPoint(x: frame.midX, y: frame.midY), delta: delta)
    return ["scrolled": true]
  case "windows":
    let app = try appAX(request)
    let windows = try attribute(app, kAXWindowsAttribute) as [AXUIElement]? ?? []
    var result: [[String: Any]] = []
    for window in windows {
      let title: String? = try attribute(window, kAXTitleAttribute)
      let identifier: String? = try attribute(window, kAXIdentifierAttribute)
      let subrole: String? = try attribute(window, kAXSubroleAttribute)
      let focused: Bool? = try attribute(window, kAXFocusedAttribute)
      let frame = try bounds(window)
      result.append([
        "title": title ?? "",
        "identifier": identifier ?? "",
        "subrole": subrole ?? "",
        "focused": focused ?? false,
        "x": Double(frame?.minX ?? 0),
        "y": Double(frame?.minY ?? 0),
        "width": Double(frame?.width ?? 0),
        "height": Double(frame?.height ?? 0),
      ])
    }
    return ["windows": result]
  case "cg-windows":
    let raw =
      CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
      as? [[String: Any]] ?? []
    var windows: [[String: Any]] = []
    for item in raw {
      let bounds = item[kCGWindowBounds as String] as? [String: CGFloat] ?? [:]
      windows.append([
        "owner_pid": item[kCGWindowOwnerPID as String] as? Int ?? 0,
        "owner": item[kCGWindowOwnerName as String] as? String ?? "",
        "title": item[kCGWindowName as String] as? String ?? "",
        "layer": item[kCGWindowLayer as String] as? Int ?? 0,
        "x": Double(bounds["X"] ?? 0),
        "y": Double(bounds["Y"] ?? 0),
        "width": Double(bounds["Width"] ?? 0),
        "height": Double(bounds["Height"] ?? 0),
      ])
    }
    return ["windows": windows]
  case "input-source":
    return ["id": currentInputSourceID() ?? ""]
  case "ocr-window":
    guard let pid = request.pid, let window = try focusedWindow(request),
      let frame = try bounds(window)
    else { return ["present": false, "text": "", "matches": false] }
    let image = try await captureWindow(pid: pid, outer: frame)
    let text = try recognizeText(image: image)
    let folded = foldOCR(text)
    let labels = request.labels ?? request.expected.map { [$0] } ?? []
    let matched = labels.filter { folded.contains(foldOCR($0)) }
    let missing = labels.filter { !folded.contains(foldOCR($0)) }
    return [
      "present": true,
      "text": text,
      "matches": missing.isEmpty,
      "matched": matched,
      "missing": missing,
    ]
  case "select-input-source":
    guard let target = request.expected else {
      throw Blocked("select-input-source requires a source id")
    }
    return ["selected": selectInputSource(target)]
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
