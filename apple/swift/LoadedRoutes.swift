// Build the route table once from the loaded plan. A fitted height, unlike its
// declaration, belongs to one presentation and must follow that visit.
private final class LoadedRoutes {
  typealias Detent = UISheetPresentationController.Detent

  struct Stop {
    let declared: Int
    let unit: String
    let value: Double
    let id: Detent.Identifier
  }

  struct Preferences {
    let edgeAttached: Bool
    let scrollExpands: Bool?
    let widthFollows: Bool?
    let undimmed: Int
  }

  let insets: ExactInsetReaders
  var sizes: [UInt32: (style: UIModalPresentationStyle, width: CGFloat)] = [:]
  var preferences: [UInt32: Preferences] = [:]
  var routes: [UInt32: [Stop]] = [:]
  var fitted: Set<UInt32> = []

  init(_ session: UnsafeMutableRawPointer) {
    insets = exact_session_inset_readers(session)
    let context = Unmanaged.passUnretained(self).toOpaque()
    exact_session_sheet_preferences(
      session, context,
      { raw, route, form, width in
        guard let raw else { return }
        let table = Unmanaged<LoadedRoutes>.fromOpaque(raw).takeUnretainedValue()
        table.sizes[route] = (form ? .formSheet : .pageSheet, CGFloat(width))
      },
      { raw, route, edge, expands, follows, limit in
        guard let raw else { return }
        let table = Unmanaged<LoadedRoutes>.fromOpaque(raw).takeUnretainedValue()
        table.preferences[route] = Preferences(
          edgeAttached: edge, scrollExpands: expands?.pointee,
          widthFollows: follows?.pointee, undimmed: limit)
      })
    exact_session_route_stops(session, context) {
      raw, route, index, unit, value in
      guard let raw, let unit else { return }
      let table = Unmanaged<LoadedRoutes>.fromOpaque(raw).takeUnretainedValue()
      let name = String(cString: unit)
      let id: Detent.Identifier
      switch name {
      case "medium": id = .medium
      case "large": id = .large
      default: id = .init("exact.route.\(route).\(name).\(index)")
      }
      if name == "fit" { table.fitted.insert(route) }
      table.routes[route, default: []].append(
        Stop(declared: index, unit: name, value: value, id: id))
    }
  }

  func identifier(_ route: UInt32, _ index: Int) -> Detent.Identifier? {
    guard index > 0 else { return nil }
    return routes[route]?.first { $0.declared == index - 1 }?.id
  }

  @MainActor
  func apply(_ route: UInt32, to sheet: UISheetPresentationController) {
    guard let options = preferences[route] else { return }
    if options.edgeAttached { sheet.prefersEdgeAttachedInCompactHeight = true }
    if let expands = options.scrollExpands {
      sheet.prefersScrollingExpandsWhenScrolledToEdge = expands
    }
    if let follows = options.widthFollows {
      sheet.widthFollowsPreferredContentSizeWhenEdgeAttached = follows
    }
    if let limit = identifier(route, options.undimmed) {
      sheet.largestUndimmedDetentIdentifier = limit
    }
  }

  @MainActor
  func detents(_ host: SessionView, _ route: UInt32, _ visit: UInt64) -> [Detent]? {
    routes[route]?.map { stop in
      switch stop.unit {
      case "medium": return .medium()
      case "large": return .large()
      case "fit": return fittedRouteDetent(host, visit, stop.id)
      case "pct":
        return .custom(identifier: stop.id) { max(1, $0.maximumDetentValue * CGFloat(stop.value)) }
      default:
        return .custom(identifier: stop.id) {
          min(max(1, CGFloat(stop.value)), $0.maximumDetentValue)
        }
      }
    }
  }
}

@MainActor private func loadedRoutes(_ view: SessionView) -> LoadedRoutes? {
  guard let session = view.session else { return nil }
  let key = unsafeBitCast(LoadedRoutes.self, to: UnsafeRawPointer.self)
  if let stops = objc_getAssociatedObject(view, key) as? LoadedRoutes { return stops }
  let stops = LoadedRoutes(session)
  objc_setAssociatedObject(view, key, stops, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  return stops
}

@MainActor func configureRouteSheet(
  _ view: SessionView, _ route: UInt32, _ nav: UINavigationController
) {
  let size = loadedRoutes(view)?.sizes[route]
  nav.modalPresentationStyle = size?.style ?? .automatic
  if let width = size?.width, width > 0 {
    // UIKit caps a form's detents at the preferred height, even when it is zero.
    nav.preferredContentSize = CGSize(width: width, height: view.bounds.height)
  }
}

@MainActor func routeInitialDetent(_ view: SessionView, _ route: UInt32)
  -> UISheetPresentationController.Detent.Identifier?
{
  guard let stops = loadedRoutes(view)?.routes[route], stops.first?.declared != 0 else {
    return nil
  }
  return stops.first { $0.declared == 0 }?.id
}

@MainActor func requestedSheetStop(_ view: SessionView, _ root: ExactSceneEntry)
  -> UISheetPresentationController.Detent.Identifier?
{
  guard let row: ExactSceneChrome = view.snapshot?.row(root.node, .chrome),
    row.selected_detent > 0
  else { return nil }
  return loadedRoutes(view)?.identifier(root.route, Int(row.selected_detent))
}
