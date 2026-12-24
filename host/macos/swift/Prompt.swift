import AppKit

private final class MacPrompt: MacAlertPresentation {
  let field: ExactSceneTarget

  init(_ target: ExactSceneTarget, _ actions: [MacDialogActionSpec], field: ExactSceneTarget) {
    self.field = field
    super.init(target: target, actions: actions)
  }
}

extension MacDialogHost {
  func promptPresentation(
    _ spec: MacDialogSpec, _ target: ExactSceneTarget, in scene: Snapshot, visible: Bool
  ) -> MacAlertPresentation? {
    guard visible, spec.kind == 0,
      let id = scene.subtree(scene.children(target.node)).first(where: {
        scene.node($0)?.kind == SceneKind.field.rawValue
      }),
      let field = scene.dialogTarget(id)
    else { return nil }
    return MacPrompt(target, spec.actions, field: field)
  }

  func hostsPrompt(_ node: UInt32) -> Bool {
    openAlerts.values.contains { ($0 as? MacPrompt)?.field.node == node }
  }

  func missingPrompt(_ id: UInt32, in scene: Snapshot) -> Bool {
    guard let field = (openAlerts[id] as? MacPrompt)?.field else { return false }
    return scene.node(field.node)?.generation != field.generation
  }

  func finishPrompt(_ presentation: MacAlertPresentation) -> Bool {
    guard presentation is MacPrompt else { return true }
    // Committing a change can replace this presentation.
    presentation.window?.makeFirstResponder(nil)
    return ownsAlert(presentation)
  }

  func mountPrompt(_ alert: NSAlert, _ opening: MacDialogOpening, _ host: SessionView) {
    let dialog = opening.node
    guard let target = (openAlerts[dialog] as? MacPrompt)?.field,
      let field = host.views[target.node] as? NSTextField,
      let index = field.superview?.subviews.firstIndex(of: field)
    else { return }

    field.removeFromSuperview()
    field.setFrameSize(NSSize(width: 240, height: field.intrinsicContentSize.height))
    alert.accessoryView = field
    alert.window.initialFirstResponder = field
    opening.detach = { [weak host, weak alert] in
      alert?.window.initialFirstResponder = nil
      alert?.accessoryView = nil
      field.removeFromSuperview()
      let id = target.node
      guard let host, let scene = host.snapshot, scene.node(id)?.generation == target.generation,
        host.views[id] === field
      else { return }
      let parent = host.placement(id, in: scene).parent
      if index < parent.subviews.count {
        parent.addSubview(field, positioned: .below, relativeTo: parent.subviews[index])
      } else {
        parent.addSubview(field)
      }
      host.resnapDescendants(dialog, in: scene)
    }
  }
}
