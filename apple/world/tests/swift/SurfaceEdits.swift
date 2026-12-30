import Foundation

extension SurfaceView {
  var handle: OpaquePointer? { OpaquePointer(Unmanaged.passUnretained(self).toOpaque()) }
  var onRefusal: ((String) -> Void)? { { preconditionFailure($0) } }
}

@MainActor private func canvas(_ handle: OpaquePointer) -> SurfaceView {
  Unmanaged<SurfaceView>.fromOpaque(UnsafeRawPointer(handle)).takeUnretainedValue()
}

@MainActor func exact_world_surface_text(
  _ handle: OpaquePointer, _ text: UnsafePointer<UInt8>?, _ length: Int, _ start: Int, _ end: Int
) -> Bool {
  let value = String(decoding: UnsafeBufferPointer(start: text, count: length), as: UTF8.self)
  let prefix =
    end == 0 ? "+" : (start == 0 && end == value.utf16.count ? "~" : "~[\(start),\(end)]")
  canvas(handle).edits.append(prefix + value)
  return true
}

@MainActor func exact_world_surface_delete(_ handle: OpaquePointer, _ forward: Bool) -> Bool {
  canvas(handle).edits.append(forward ? "forward" : "back")
  return true
}

@MainActor func exact_world_surface_cursor(
  _ handle: OpaquePointer, _ out: UnsafeMutablePointer<Float>
) -> Bool {
  out[0] = 20
  out[1] = 40
  out[2] = 18
  return true
}
