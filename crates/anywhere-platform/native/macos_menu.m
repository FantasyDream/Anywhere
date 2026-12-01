#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#import "macos_process.h"

static const NSUInteger kMaxMenuItems = 2000;
static _Thread_local CFAbsoluteTime menu_deadline;
static _Thread_local BOOL menu_incomplete;
static _Thread_local NSUInteger menu_visited;
static _Thread_local AXError menu_ax_failure;
static _Thread_local CFTimeInterval menu_request_timeout;
static _Thread_local char menu_failure_operation[64];

// Keep execution errors distinct from a missing or ambiguous menu path.
// Status 9 covers a deadline, a traversal limit, or an AX messaging failure.
static int menu_ax_status(AXError error, int fallback) {
  if (error == kAXErrorAPIDisabled) return 7;
  if (error == kAXErrorCannotComplete) return 9;
  return fallback;
}

static void menu_note_ax_error(AXError error) {
  if (error == kAXErrorAPIDisabled) {
    menu_ax_failure = error;
    menu_incomplete = YES;
  } else if (error == kAXErrorCannotComplete || error == kAXErrorInvalidUIElement) {
    if (menu_ax_failure != kAXErrorAPIDisabled) menu_ax_failure = error;
    menu_incomplete = YES;
  }
}

static void menu_note_operation(AXError error, CFStringRef operation) {
  if (error != kAXErrorAPIDisabled && error != kAXErrorCannotComplete &&
      error != kAXErrorInvalidUIElement)
    return;
  CFStringGetCString(operation, menu_failure_operation, sizeof(menu_failure_operation),
                     kCFStringEncodingUTF8);
}

static int menu_interrupted_status(void) { return menu_ax_failure == kAXErrorAPIDisabled ? 7 : 9; }

static BOOL menu_expired(void) {
  if (menu_deadline > 0 && CFAbsoluteTimeGetCurrent() >= menu_deadline) menu_incomplete = YES;
  return menu_incomplete;
}

static char *dup_json(id object) {
  if (!object) return NULL;
  NSData *data = [NSJSONSerialization dataWithJSONObject:object options:0 error:NULL];
  if (!data) return NULL;
  NSString *json = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
  return json ? strdup(json.UTF8String) : NULL;
}

static char *dup_status(NSString *status, id items) {
  NSMutableDictionary *payload = [NSMutableDictionary dictionaryWithObject:status forKey:@"status"];
  if (items) payload[@"items"] = items;
  return dup_json(payload);
}

// AX messaging timeouts belong to this exact object, not its descendants or
// equal references. Bound every menu/window request by the remaining deadline.
static BOOL ax_prepare(AXUIElementRef element) {
  if (!element || menu_expired()) return NO;
  CFTimeInterval remaining = menu_deadline > 0 ? menu_deadline - CFAbsoluteTimeGetCurrent() : 0.1;
  CFTimeInterval perRequest = menu_request_timeout > 0 ? menu_request_timeout : 0.1;
  if (remaining <= 0) {
    menu_incomplete = YES;
    return NO;
  }
  AXError error = AXUIElementSetMessagingTimeout(
      element, (float)(remaining < perRequest ? remaining : perRequest));
  if (error != kAXErrorSuccess) {
    menu_note_ax_error(error);
    menu_note_operation(error, CFSTR("AXMessagingTimeout"));
    menu_incomplete = YES;
    return NO;
  }
  return YES;
}

static id ax_value(AXUIElementRef element, CFStringRef attribute) {
  if (!ax_prepare(element)) return nil;
  CFTypeRef value = NULL;
  AXError error = AXUIElementCopyAttributeValue(element, attribute, &value);
  menu_note_ax_error(error);
  menu_note_operation(error, attribute);
  if (error != kAXErrorSuccess || !value || menu_expired()) {
    if (value) CFRelease(value);
    return nil;
  }
  return CFBridgingRelease(value);
}

static NSString *ax_string(AXUIElementRef element, CFStringRef attribute) {
  id value = ax_value(element, attribute);
  return [value isKindOfClass:NSString.class] ? value : nil;
}

static BOOL ax_bool(AXUIElementRef element, CFStringRef attribute, BOOL fallback) {
  id value = ax_value(element, attribute);
  if ([value isKindOfClass:NSNumber.class]) return [value boolValue];
  return fallback;
}

static BOOL ax_has_press(AXUIElementRef element) {
  if (!ax_prepare(element)) return NO;
  CFArrayRef names = NULL;
  AXError error = AXUIElementCopyActionNames(element, &names);
  menu_note_ax_error(error);
  menu_note_operation(error, CFSTR("AXActionNames"));
  if (error != kAXErrorSuccess || !names || menu_expired()) {
    if (names) CFRelease(names);
    return NO;
  }
  NSArray *array = CFBridgingRelease(names);
  return [array containsObject:(__bridge NSString *)kAXPressAction];
}

static BOOL is_apple_menu_title(NSString *title) {
  if (![title isKindOfClass:NSString.class] || title.length == 0) return YES;
  if ([title isEqualToString:@""]) return YES;
  NSString *folded = title.lowercaseString;
  return [folded isEqualToString:@"apple"] || [folded isEqualToString:@"苹果"] ||
         [folded isEqualToString:@"蘋果"];
}

static BOOL is_separator_title(NSString *title) {
  if (![title isKindOfClass:NSString.class]) return YES;
  NSString *trimmed =
      [title stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
  if (trimmed.length == 0) return YES;
  if ([trimmed isEqualToString:@"-"] || [trimmed isEqualToString:@"–"] ||
      [trimmed isEqualToString:@"—"]) {
    return YES;
  }
  NSCharacterSet *dashes = [NSCharacterSet characterSetWithCharactersInString:@"-–—"];
  return [trimmed rangeOfCharacterFromSet:dashes.invertedSet].location == NSNotFound;
}

// Read each node's presentation and descendants in one cross-process AX request.
static NSDictionary *menu_attributes(AXUIElementRef element) {
  if (!ax_prepare(element)) return @{};
  NSArray *names = @[
    (__bridge id)kAXRoleAttribute, (__bridge id)kAXTitleAttribute,
    (__bridge id)kAXIdentifierAttribute, (__bridge id)kAXEnabledAttribute,
    (__bridge id)kAXChildrenAttribute, (__bridge id)kAXMenuItemCmdCharAttribute,
    (__bridge id)kAXMenuItemCmdVirtualKeyAttribute, (__bridge id)kAXMenuItemCmdModifiersAttribute
  ];
  CFArrayRef raw = NULL;
  AXError error =
      AXUIElementCopyMultipleAttributeValues(element, (__bridge CFArrayRef)names, 0, &raw);
  menu_note_ax_error(error);
  menu_note_operation(error, CFSTR("AXMultipleAttributes"));
  if (error != kAXErrorSuccess || !raw || menu_expired()) {
    if (raw) CFRelease(raw);
    return @{};
  }
  NSArray *values = CFBridgingRelease(raw);
  NSMutableDictionary *result = [NSMutableDictionary dictionary];
  for (NSUInteger index = 0; index < MIN(names.count, values.count); index++) {
    id value = values[index];
    if (CFGetTypeID((__bridge CFTypeRef)value) == AXValueGetTypeID() &&
        AXValueGetType((__bridge AXValueRef)value) == kAXValueAXErrorType) {
      AXError attributeError = kAXErrorSuccess;
      AXValueGetValue((__bridge AXValueRef)value, kAXValueAXErrorType, &attributeError);
      CFStringRef attrName = (__bridge CFStringRef)names[index];
      BOOL structural =
          CFEqual(attrName, kAXRoleAttribute) || CFEqual(attrName, kAXChildrenAttribute);
      if (attributeError == kAXErrorAPIDisabled || structural) {
        menu_note_ax_error(attributeError);
        menu_note_operation(attributeError, attrName);
      }
    } else if (value != NSNull.null) {
      result[names[index]] = value;
    }
  }
  return result;
}

static NSArray *menu_entries(id raw, NSUInteger depth) {
  if (depth > 16 || ++menu_visited > 20000 || menu_expired()) {
    menu_incomplete = YES;
    return @[];
  }
  if (![raw isKindOfClass:NSArray.class]) return @[];
  NSMutableArray *entries = [NSMutableArray array];
  for (id childObject in raw) {
    NSDictionary *values = menu_attributes((__bridge AXUIElementRef)childObject);
    NSString *role = values[(__bridge id)kAXRoleAttribute];
    if ([role isEqual:@"AXMenu"] || [role isEqual:@"AXMenuBar"]) {
      [entries
          addObjectsFromArray:menu_entries(values[(__bridge id)kAXChildrenAttribute], depth + 1)];
    } else if ([role isEqual:@"AXMenuItem"] || [role isEqual:@"AXMenuBarItem"]) {
      id title = values[(__bridge id)kAXTitleAttribute];
      id identifier = values[(__bridge id)kAXIdentifierAttribute];
      [entries addObject:@{
        @"element" : childObject,
        @"role" : role,
        @"title" : [title isKindOfClass:NSString.class] ? title : @"",
        @"identifier" : [identifier isKindOfClass:NSString.class] ? identifier : @"",
        @"attributes" : values
      }];
    }
    if (menu_expired()) break;
  }
  return entries;
}

static NSString *shortcut_values(NSDictionary *values) {
  id character = values[(__bridge id)kAXMenuItemCmdCharAttribute];
  NSString *cmd = [character isKindOfClass:NSString.class] ? character : nil;
  if (cmd.length == 0) {
    id key = values[(__bridge id)kAXMenuItemCmdVirtualKeyAttribute];
    if ([key isKindOfClass:NSNumber.class]) {
      cmd = @{
        @36 : @"↩",
        @48 : @"⇥",
        @49 : @"Space",
        @51 : @"⌫",
        @53 : @"⎋",
        @115 : @"↖",
        @119 : @"↘",
        @116 : @"⇞",
        @121 : @"⇟",
        @117 : @"⌦",
        @123 : @"←",
        @124 : @"→",
        @125 : @"↓",
        @126 : @"↑",
        @122 : @"F1",
        @120 : @"F2",
        @99 : @"F3",
        @118 : @"F4",
        @96 : @"F5",
        @97 : @"F6",
        @98 : @"F7",
        @100 : @"F8",
        @101 : @"F9",
        @109 : @"F10",
        @103 : @"F11",
        @111 : @"F12"
      }[key];
    }
  }
  if (cmd.length == 0) return nil;
  id modifiersValue = values[(__bridge id)kAXMenuItemCmdModifiersAttribute];
  unsigned long modifiers =
      [modifiersValue isKindOfClass:NSNumber.class] ? [modifiersValue unsignedLongValue] : 0;
  BOOL noCommand = (modifiers & (1UL << 3)) != 0;
  BOOL shift = (modifiers & (1UL << 0)) != 0;
  BOOL option = (modifiers & (1UL << 1)) != 0;
  BOOL control = (modifiers & (1UL << 2)) != 0;
  NSMutableString *out = [NSMutableString string];
  if (control) [out appendString:@"⌃"];
  if (option) [out appendString:@"⌥"];
  if (shift) [out appendString:@"⇧"];
  if (!noCommand) [out appendString:@"⌘"];
  [out appendString:cmd.uppercaseString];
  return out;
}

// All references are confined to the current bounded request.
static NSArray *menu_children(AXUIElementRef element) {
  return menu_entries(ax_value(element, kAXChildrenAttribute), 0);
}

static NSDictionary *unique_entry(NSArray *entries, NSString *title, NSString *identifier) {
  NSDictionary *match = nil;
  for (NSDictionary *entry in entries) {
    // Some apps expose a selector (e.g. handleAction:) as every item's ID.
    // Use the displayed title together with the exact ID, never title fallback
    // after an ID disappears. Duplicate pairs still cannot be relocated safely.
    BOOL matches = [entry[@"title"] isEqualToString:title] &&
                   (identifier.length == 0 || [entry[@"identifier"] isEqualToString:identifier]);
    if (matches) {
      if (match) return nil;  // Ambiguous identity must never execute an arbitrary item.
      match = entry;
    }
  }
  return match;
}

static void collect_entries(NSArray *children, NSArray *path, NSArray *identifiers,
                            NSMutableArray *out, BOOL parentEnabled) {
  if (path.count >= 12) {
    menu_incomplete = YES;
    return;
  }
  if (menu_expired()) return;
  NSCountedSet *pairs = [NSCountedSet set];
  NSCountedSet *titles = [NSCountedSet set];
  for (NSDictionary *entry in children) {
    [pairs addObject:@[ entry[@"title"], entry[@"identifier"] ]];
    [titles addObject:entry[@"title"]];
  }
  for (NSDictionary *entry in children) {
    if (++menu_visited > 20000 || out.count >= kMaxMenuItems || menu_expired()) {
      menu_incomplete = YES;
      return;
    }
    AXUIElementRef child = (__bridge AXUIElementRef)entry[@"element"];
    NSString *role = entry[@"role"], *title = entry[@"title"];
    if (path.count == 0 && is_apple_menu_title(title)) continue;
    if (is_separator_title(title)) continue;
    NSString *identifier = entry[@"identifier"];
    // Require a unique title/ID pair in this parent, preserving the ID in the locator.
    if ((identifier.length ? [pairs countForObject:@[ title, identifier ]]
                           : [titles countForObject:title]) != 1)
      continue;
    NSArray *nextPath = [path arrayByAddingObject:title];
    NSArray *nextIdentifiers =
        [identifiers arrayByAddingObject:identifier.length ? (id)identifier : NSNull.null];
    NSDictionary *values = entry[@"attributes"];
    NSArray *descendants = menu_entries(values[(__bridge id)kAXChildrenAttribute], 0);
    id enabledValue = values[(__bridge id)kAXEnabledAttribute];
    BOOL enabled =
        parentEnabled && ([enabledValue isKindOfClass:NSNumber.class] ? [enabledValue boolValue]
                                                                      : descendants.count > 0);
    if (descendants.count > 0) {
      collect_entries(descendants, nextPath, nextIdentifiers, out, enabled);
      continue;
    }
    if (![role isEqualToString:@"AXMenuItem"] || !ax_has_press(child)) continue;
    NSMutableDictionary *item = [@{
      @"title" : title,
      @"menu_path" : nextPath,
      @"identifiers" : nextIdentifiers,
      @"enabled" : @(enabled),
    } mutableCopy];
    NSString *shortcut = shortcut_values(values);
    if (shortcut.length) item[@"shortcut"] = shortcut;
    [out addObject:item];
  }
}

static void collect_items(AXUIElementRef element, NSArray *path, NSArray *identifiers,
                          NSMutableArray *out, BOOL parentEnabled) {
  collect_entries(menu_children(element), path, identifiers, out, parentEnabled);
}

static AXUIElementRef locate(AXUIElementRef root, NSArray *titles, NSArray *identifiers,
                             int *status) {
  if (status) *status = 6;
  if (titles.count == 0 || titles.count != identifiers.count) return NULL;
  AXUIElementRef current = root;
  CFRetain(current);
  for (NSUInteger depth = 0; depth < titles.count; depth++) {
    id title = titles[depth], identifier = identifiers[depth];
    if (![title isKindOfClass:NSString.class] ||
        (identifier != NSNull.null && ![identifier isKindOfClass:NSString.class])) {
      CFRelease(current);
      return NULL;
    }
    NSArray *children = menu_children(current);
    NSDictionary *entry =
        unique_entry(children, title, identifier == NSNull.null ? nil : identifier);
    // Relocation must agree with the displayed snapshot, not only with an AX ID
    // which the application may have reassigned. Missing IDs must stay missing.
    NSString *expectedIdentifier = identifier == NSNull.null ? @"" : identifier;
    BOOL snapshotMatches = entry && [entry[@"title"] isEqualToString:title] &&
                           [entry[@"identifier"] isEqualToString:expectedIdentifier];
    if (!snapshotMatches || menu_expired()) {
      if (status) *status = menu_expired() ? menu_interrupted_status() : 3;
      CFRelease(current);
      return NULL;
    }
    AXUIElementRef next = (__bridge AXUIElementRef)entry[@"element"];
    // A disabled ancestor makes the leaf non-executable as well.
    if (depth + 1 < titles.count && !ax_bool(next, kAXEnabledAttribute, YES)) {
      if (status) *status = menu_expired() ? menu_interrupted_status() : 4;
      CFRelease(current);
      return NULL;
    }
    CFRetain(next);
    CFRelease(current);
    current = next;
  }
  if (menu_expired()) {
    if (status) *status = menu_interrupted_status();
    CFRelease(current);
    return NULL;
  }
  if (status) *status = 0;
  return current;
}

// Recheck the leaf after Enabled: those AX reads can themselves observe a menu update.
static int press_snapshot(AXUIElementRef item, NSString *title, id identifier,
                          BOOL (^targetStillCurrent)(void)) {
  BOOL enabled = ax_bool(item, kAXEnabledAttribute, NO);
  if (menu_expired()) return menu_interrupted_status();
  if (!enabled) return 4;
  NSString *expectedIdentifier = identifier == NSNull.null ? @"" : identifier;
  NSString *currentTitle = ax_string(item, kAXTitleAttribute) ?: @"";
  NSString *currentIdentifier = ax_string(item, kAXIdentifierAttribute) ?: @"";
  if (menu_expired()) return menu_interrupted_status();
  if (![currentTitle isEqualToString:title] ||
      ![currentIdentifier isEqualToString:expectedIdentifier])
    return 3;
  if (!targetStillCurrent()) return 1;
  if (!ax_prepare(item)) return menu_interrupted_status();
  AXError press = AXUIElementPerformAction(item, kAXPressAction);
  return press == kAXErrorSuccess
             ? 0
             : menu_ax_status(press, press == kAXErrorInvalidUIElement ? 3 : 5);
}

static NSString *process_instance(NSRunningApplication *app) {
  return launcher_process_instance(app.processIdentifier);
}

static BOOL application_identity_matches(NSDictionary *identity, pid_t pid, NSString *bundle,
                                         NSString *instance) {
  id expectedPid = identity[@"pid"], expectedBundle = identity[@"bundle_id"],
     expectedInstance = identity[@"instance_id"];
  return [expectedPid isKindOfClass:NSNumber.class] && [expectedPid intValue] > 0 &&
         [expectedPid intValue] == pid && [expectedBundle isKindOfClass:NSString.class] &&
         [expectedBundle length] > 0 && [expectedBundle isEqualToString:bundle] &&
         [expectedInstance isKindOfClass:NSString.class] && [expectedInstance length] > 0 &&
         [expectedInstance isEqualToString:instance];
}

static NSRunningApplication *running_app(NSDictionary *identity) {
  id pid = identity[@"pid"];
  if (![pid isKindOfClass:NSNumber.class] || [pid intValue] <= 0) return nil;
  NSRunningApplication *app =
      [NSRunningApplication runningApplicationWithProcessIdentifier:[pid intValue]];
  if (!app || app.terminated ||
      !application_identity_matches(identity, app.processIdentifier, app.bundleIdentifier,
                                    process_instance(app)))
    return nil;
  return app;
}

static NSDictionary *parse_dictionary(const char *json) {
  if (!json) return nil;
  id value = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:json length:strlen(json)]
                                             options:0
                                               error:NULL];
  return [value isKindOfClass:NSDictionary.class] ? value : nil;
}

static NSString *selected_text_error_status(AXError error) {
  switch (error) {
    case kAXErrorAttributeUnsupported:
      return @"unsupported";
    case kAXErrorNoValue:
      return @"no_selection";
    case kAXErrorAPIDisabled:
      return @"untrusted";
    case kAXErrorCannotComplete:
      return @"timeout";
    default:
      return @"unavailable";
  }
}

// Split out for synthetic AX tests; production configures a short timeout on
// the focused control, while dictionary-backed test nodes cannot accept one.
static NSDictionary *selected_text_for_app(AXUIElementRef app, BOOL configureTimeout,
                                           CFAbsoluteTime deadline) {
  CFTypeRef focused = NULL;
  AXError focusError = AXUIElementCopyAttributeValue(app, kAXFocusedUIElementAttribute, &focused);
  if (focusError != kAXErrorSuccess || !focused) {
    if (focused) CFRelease(focused);
    return @{
      @"status" :
          selected_text_error_status(focusError == kAXErrorSuccess ? kAXErrorNoValue : focusError)
    };
  }
  if (CFAbsoluteTimeGetCurrent() >= deadline) {
    CFRelease(focused);
    return @{@"status" : @"timeout"};
  }
  if (configureTimeout && CFGetTypeID(focused) == AXUIElementGetTypeID())
    AXUIElementSetMessagingTimeout((AXUIElementRef)focused, 0.15);
  CFTypeRef selected = NULL;
  AXError selectionError =
      AXUIElementCopyAttributeValue((AXUIElementRef)focused, kAXSelectedTextAttribute, &selected);
  CFRelease(focused);
  if (selectionError != kAXErrorSuccess || !selected) {
    if (selected) CFRelease(selected);
    return @{
      @"status" : selected_text_error_status(selectionError == kAXErrorSuccess ? kAXErrorNoValue
                                                                               : selectionError)
    };
  }
  if (CFAbsoluteTimeGetCurrent() >= deadline) {
    CFRelease(selected);
    return @{@"status" : @"timeout"};
  }
  if (CFGetTypeID(selected) != CFStringGetTypeID()) {
    CFRelease(selected);
    return @{@"status" : @"unsupported"};
  }
  NSString *value = (__bridge NSString *)selected;
  // Reject huge strings before encoding. UTF-16 length is a safe lower bound
  // for their UTF-8 byte length; the second check handles CJK and emoji.
  static const NSUInteger kMaxSelectedTextBytes = 16 * 1024;
  if (value.length > kMaxSelectedTextBytes ||
      [value lengthOfBytesUsingEncoding:NSUTF8StringEncoding] > kMaxSelectedTextBytes) {
    CFRelease(selected);
    return @{@"status" : @"too_large"};
  }
  NSDictionary *result =
      value.length > 0 ? @{@"status" : @"ok", @"text" : value} : @{@"status" : @"no_selection"};
  CFRelease(selected);
  return result;
}

char *launcher_selected_text(const char *application_json) {
  @autoreleasepool {
    if (!AXIsProcessTrusted()) return dup_status(@"untrusted", nil);
    NSDictionary *identity = parse_dictionary(application_json);
    NSRunningApplication *running = running_app(identity);
    if (!running) return dup_status(@"application_changed", nil);
    CFAbsoluteTime deadline = CFAbsoluteTimeGetCurrent() + 0.5;
    AXUIElementRef app = AXUIElementCreateApplication(running.processIdentifier);
    AXUIElementSetMessagingTimeout(app, 0.15);
    NSDictionary *result = selected_text_for_app(app, YES, deadline);
    CFRelease(app);
    if (!running_app(identity)) return dup_status(@"application_changed", nil);
    if (CFAbsoluteTimeGetCurrent() >= deadline) return dup_status(@"timeout", nil);
    return dup_json(result);
  }
}

int launcher_accessibility_trusted(int prompt) {
  if (AXIsProcessTrusted()) return 1;
  if (!prompt) return 0;
  void (^check)(void) = ^{
    @autoreleasepool {
      NSDictionary *options = @{(__bridge id)kAXTrustedCheckOptionPrompt : @YES};
      AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)options);
    }
  };
  if ([NSThread isMainThread])
    check();
  else
    dispatch_async(dispatch_get_main_queue(), check);
  return AXIsProcessTrusted() ? 1 : 0;
}

char *launcher_application_version(const char *bundle_id) {
  @autoreleasepool {
    if (!bundle_id) return NULL;
    NSString *identifier = [NSString stringWithUTF8String:bundle_id];
    if (identifier.length == 0) return NULL;
    NSRunningApplication *running =
        [NSRunningApplication runningApplicationsWithBundleIdentifier:identifier].firstObject;
    NSURL *url = running.bundleURL;
    if (!url) return NULL;
    NSURL *plistURL = [url URLByAppendingPathComponent:@"Contents/Info.plist"];
    NSDictionary *info = [NSDictionary dictionaryWithContentsOfURL:plistURL];
    if (![info isKindOfClass:NSDictionary.class]) {
      info = [NSBundle bundleWithURL:url].infoDictionary;
    }
    NSString *version = info[@"CFBundleShortVersionString"];
    if (![version isKindOfClass:NSString.class] || version.length == 0) {
      version = info[@"CFBundleVersion"];
    }
    if (![version isKindOfClass:NSString.class] || version.length == 0) return NULL;
    return strdup(version.UTF8String);
  }
}

// Project metadata only: read one focused window, never scan editor/chat contents.
static NSDictionary *editor_project_window_for_app(AXUIElementRef app) {
  id window = ax_value(app, kAXFocusedWindowAttribute);
  if (!window) {
    if (menu_ax_failure == kAXErrorAPIDisabled) return @{@"status" : @"untrusted"};
    return @{@"status" : menu_expired() ? @"timeout" : @"no_window"};
  }
  NSString *title = ax_string((__bridge AXUIElementRef)window, kAXTitleAttribute);
  id current = ax_value(app, kAXFocusedWindowAttribute);
  if (menu_ax_failure == kAXErrorAPIDisabled) return @{@"status" : @"untrusted"};
  if (menu_expired()) return @{@"status" : @"timeout"};
  if (!current || !CFEqual((__bridge CFTypeRef)window, (__bridge CFTypeRef)current)) {
    return @{@"status" : @"changed"};
  }
  if (!title) return @{@"status" : @"unavailable"};
  if (title.length > 8192 || [title lengthOfBytesUsingEncoding:NSUTF8StringEncoding] > 8192) {
    return @{@"status" : @"too_large"};
  }
  return @{@"status" : @"ok", @"title" : title};
}

char *launcher_editor_project_window(const char *application_json) {
  @autoreleasepool {
    NSDictionary *identity = parse_dictionary(application_json);
    NSString *bundle = identity[@"bundle_id"];
    if (![@[
          @"com.jetbrains.intellij", @"com.jetbrains.intellij.ce", @"com.jetbrains.intellij-EAP",
          @"com.microsoft.VSCode", @"com.microsoft.VSCodeInsiders",
          @"com.todesktop.230313mzl4w4u92", @"com.exafunction.windsurf", @"com.vscodium"
        ] containsObject:bundle ?: @""]) {
      return dup_status(@"unsupported", nil);
    }
    if (!AXIsProcessTrusted()) return dup_status(@"untrusted", nil);
    NSRunningApplication *running = running_app(identity);
    if (!running) return dup_status(@"changed", nil);
    menu_deadline = CFAbsoluteTimeGetCurrent() + 0.5;
    menu_incomplete = NO;
    menu_ax_failure = kAXErrorSuccess;
    menu_visited = 0;
    AXUIElementRef app = AXUIElementCreateApplication(running.processIdentifier);
    NSDictionary *result = editor_project_window_for_app(app);
    CFRelease(app);
    if (!running_app(identity)) return dup_status(@"changed", nil);
    return dup_json(result);
  }
}

// A failed scan never publishes partial items. Retry only transient AX failures,
// with fresh references and the same overall deadline; execution stays separate.
static NSDictionary *menu_discovery_attempt(AXUIElementRef app) {
  id menuBar = ax_value(app, kAXMenuBarAttribute);
  if (!menuBar) {
    if (menu_ax_failure == kAXErrorAPIDisabled) return @{@"status" : @"untrusted"};
    if (!menu_expired()) return @{@"status" : @"unavailable"};
  } else {
    NSMutableArray *items = [NSMutableArray array];
    collect_items((__bridge AXUIElementRef)menuBar, @[], @[], items, YES);
    if (menu_ax_failure == kAXErrorAPIDisabled) return @{@"status" : @"untrusted"};
    if (!menu_expired()) return @{@"status" : @"ok", @"items" : items};
  }
  return @{
    @"status" : @"timeout",
    @"ax_error" : @(menu_ax_failure),
    @"operation" : [NSString stringWithUTF8String:menu_failure_operation],
    @"deadline_reached" : @(CFAbsoluteTimeGetCurrent() >= menu_deadline)
  };
}

static NSDictionary *menu_discovery_with_retry(AXUIElementRef (^create)(void),
                                               BOOL (^current)(void)) {
  CFTimeInterval previousTimeout = menu_request_timeout;
  NSDictionary *result = @{@"status" : @"unavailable"};
  for (NSUInteger attempt = 0; attempt < 2; attempt++) {
    if (!current()) {
      result = @{@"status" : @"unavailable"};
      break;
    }
    if (CFAbsoluteTimeGetCurrent() >= menu_deadline) break;
    menu_incomplete = NO;
    menu_visited = 0;
    menu_ax_failure = kAXErrorSuccess;
    menu_failure_operation[0] = '\0';
    // Slow Java accessibility requests get a larger per-object allowance on
    // the sole retry, without extending the original three-second deadline.
    menu_request_timeout = attempt == 0 ? 0.1 : 0.25;
    AXUIElementRef app = create();
    if (!app) break;
    result = menu_discovery_attempt(app);
    CFRelease(app);
    if (!current()) {
      result = @{@"status" : @"unavailable"};
      break;
    }
    BOOL transient =
        menu_ax_failure == kAXErrorCannotComplete || menu_ax_failure == kAXErrorInvalidUIElement;
    if (![result[@"status"] isEqualToString:@"timeout"] || !transient ||
        CFAbsoluteTimeGetCurrent() + 0.05 >= menu_deadline || attempt == 1)
      break;
    usleep(20000);
  }
  menu_request_timeout = previousTimeout;
  return result;
}

char *launcher_discover_menu_actions(const char *application_json) {
  @autoreleasepool {
    if (!AXIsProcessTrusted()) return dup_status(@"untrusted", nil);
    NSDictionary *identity = parse_dictionary(application_json);
    NSRunningApplication *running = running_app(identity);
    if (!running) return dup_status(@"unavailable", nil);
    menu_deadline = CFAbsoluteTimeGetCurrent() + 3.0;
    return dup_json(menu_discovery_with_retry(
        ^AXUIElementRef {
          return AXUIElementCreateApplication(running.processIdentifier);
        },
        ^BOOL {
          return running_app(identity) != nil;
        }));
  }
}

// 0 ok, 1 wrong process, 2 no menu, 3 missing/ambiguous, 4 disabled, 5 press failed,
// 6 invalid locator, 7 untrusted, 8 activation failed, 9 incomplete/AX timeout.
int launcher_perform_menu_action(const char *application_json, const char *locator_json) {
  @autoreleasepool {
    if (!AXIsProcessTrusted()) return 7;
    NSDictionary *identity = parse_dictionary(application_json);
    NSDictionary *locator = parse_dictionary(locator_json);
    NSArray *titles = locator[@"titles"], *identifiers = locator[@"identifiers"];
    if (![titles isKindOfClass:NSArray.class] || ![identifiers isKindOfClass:NSArray.class] ||
        titles.count == 0 || titles.count != identifiers.count ||
        ![locator[@"bundle_id"] isEqual:identity[@"bundle_id"]])
      return 6;
    NSRunningApplication *running = running_app(identity);
    if (!running) return 1;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    [running activateWithOptions:NSApplicationActivateAllWindows];
#pragma clang diagnostic pop
    // Activation is asynchronous. A fixed sleep does not prove the target is active.
    for (NSUInteger attempt = 0; attempt < 15 && !running.active; attempt++) usleep(10000);
    if (!running.active && running.bundleURL) {
      NSWorkspaceOpenConfiguration *config = [NSWorkspaceOpenConfiguration configuration];
      config.activates = YES;
      config.createsNewApplicationInstance = NO;
      dispatch_semaphore_t done = dispatch_semaphore_create(0);
      [NSWorkspace.sharedWorkspace
          openApplicationAtURL:running.bundleURL
                 configuration:config
             completionHandler:^(NSRunningApplication *activated, NSError *error) {
               (void)activated;
               (void)error;
               dispatch_semaphore_signal(done);
             }];
      dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 250 * NSEC_PER_MSEC));
      for (NSUInteger attempt = 0; attempt < 15 && !running.active; attempt++) usleep(10000);
    }
    if (!running.active || !running_app(identity)) return 8;
    menu_deadline = CFAbsoluteTimeGetCurrent() + 3.0;
    menu_incomplete = NO;
    menu_visited = 0;
    menu_ax_failure = kAXErrorSuccess;
    AXUIElementRef app = AXUIElementCreateApplication(running.processIdentifier);
    id menuBar = ax_value(app, kAXMenuBarAttribute);
    CFRelease(app);
    if (!menuBar) {
      return menu_expired() ? menu_interrupted_status() : 2;
    }
    int locateStatus = 3;
    AXUIElementRef item =
        locate((__bridge AXUIElementRef)menuBar, titles, identifiers, &locateStatus);
    if (!item) return locateStatus;
    int status = press_snapshot(item, titles.lastObject, identifiers.lastObject, ^BOOL {
      return running.active && running_app(identity) != nil;
    });
    CFRelease(item);
    return status;
  }
}
