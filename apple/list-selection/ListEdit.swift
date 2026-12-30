import UIKit

/// Passing nil asks whether the list can take focus, even before a command is enabled.
@MainActor func listEditButton(
  _ host: SessionView, _ scene: Snapshot, _ list: UInt32, _ edit: ListEdit?
) -> ExactSceneNode? {
  guard scene.inCommandPresentation(host, list),
    edit == nil || host.accessState(list) & SceneState.selected != 0,
    let menu: ExactSceneContextMenu = scene.row(list, .contextmenu)
  else { return nil }
  func matches(_ key: Shortcut) -> Bool {
    guard key.flags == .command, let command = ListEdit(rawValue: key.input) else { return false }
    return edit == nil || edit == command
  }
  func find(_ parent: UInt32) -> ExactSceneNode? {
    for id in scene.children(parent) where !menuHidden(scene, id) {
      if let command: ExactSceneMenuCommand = scene.row(id, .menucommand), command.flags & 4 != 0,
        let node = scene.node(id),
        edit == nil
          || command.flags & 1 == 0 && scene.acceptsTarget(id, generation: node.generation),
        Shortcut.read(scene, id).contains(where: matches)
      {
        return node
      }
      if let nested = find(id) { return nested }
    }
    return nil
  }
  return find(menu.target)
}

extension ListCommands {
  override func copy(_ sender: Any?) { performEdit(.copy) }
  override func cut(_ sender: Any?) { performEdit(.cut) }

  private func performEdit(_ edit: ListEdit) {
    guard let (host, scene) = focusedList, let button = listEditButton(host, scene, list, edit),
      let target = scene.nativeTarget(list),
      host.postNativeInput(target, .contextmenu)
    else { return }
    // Capture the keys before dispatching the menu button, as a long press does.
    host.runPosted(shown: true) { [weak self] delivered in
      guard delivered, let self, let (current, live) = self.focusedList,
        let command = listEditButton(current, live, self.list, edit), command.node == button.node,
        command.generation == button.generation
      else { return }
      current.dispatchPress(command.node, generation: command.generation, snapshot: live)
    }
  }
}
