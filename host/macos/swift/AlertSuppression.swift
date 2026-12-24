import AppKit

struct MacAlertSuppression {
  private var target: ExactSceneTarget?
  private var button: NSButton?
  private var published: Bool?

  mutating func mount(_ alert: NSAlert, _ dialog: UInt32, _ scene: Snapshot) {
    guard
      let id = scene.children(dialog).first(where: {
        scene.node($0)?.kind == SceneKind.checkbox.rawValue
      })
    else { return }
    alert.showsSuppressionButton = true
    target = scene.dialogTarget(id)
    button = alert.suppressionButton
    _ = sync(dialog, scene)
  }

  mutating func sync(_ dialog: UInt32, _ scene: Snapshot) -> Bool {
    guard let target else { return true }
    let id = target.node
    guard let button, scene.node(id)?.generation == target.generation,
      scene.parent(id) == Int64(dialog)
    else { return false }
    let title = scene.name(id)
    if button.title != title { button.title = title }
    let enabled = scene.acceptsTarget(id, generation: target.generation)
    let row: ExactSceneFormControl? = scene.row(id, .formcontrol)
    let checked = scene.formChecked(id, flags: row?.flags ?? 0)
    // Keep the user's pending edit across unrelated revisions.
    if published != checked || (button.isEnabled && !enabled) {
      button.state = checked ? .on : .off
      published = checked
    }
    if button.isEnabled != enabled { button.isEnabled = enabled }
    return true
  }

  func commit(_ host: SessionView) -> Bool {
    guard let target else { return true }
    guard let button, let scene = host.snapshot, !host.retired,
      scene.node(target.node)?.generation == target.generation
    else { return false }
    let checked = button.state == .on
    guard checked != published, scene.acceptsTarget(target.node, generation: target.generation)
    else { return true }
    return postMacControlValue(host: host, nodeId: target.node, value: String(checked))
  }
}
