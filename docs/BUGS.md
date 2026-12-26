# Known limitations and follow-ups

## DMA-BUF (GPU) presentation of Ladybird frames

Status: blocked on retblast/gpui#8 (DMA-BUF texture import).

Current behavior: `src/backend/ladybird_shim.cpp` calls
`set_presents_from_cpu_memory(true)`. Every frame is read back through
`SharedImageBuffer::bitmap_if_present()`, copied to RGBA, and re-uploaded
by GPUI into its CPU atlas. The shim logs the compositor GPU device
identity and any frame with no CPU bitmap so this stays observable.

What the GPU path needs, once gpui#8 lands:

1. Flip to `set_presents_from_cpu_memory(false)` so the compositor
   produces GPU `SharedImageBuffer`s instead of CPU bitmaps.
2. Export the buffer via `SharedImageBuffer::linux_dmabuf_handle()` /
   `export_shared_image()` — this is a multi-plane `LinuxDmaBufHandle`
   (format, stride, modifier, per-plane `IPC::File` handles, optional
   sync fence), not a single fd. The shim must dup the plane fds and
   pass format/stride/modifier/fence through the FFI.
3. GPUI must import those buffers as textures (gpui#8) and the Rust
   side must paint them instead of `build_render_image`'s RGBA path.
4. Keep the CPU path as fallback: if import fails or the buffer has
   no bitmap, fall back to the current copy path rather than painting
   blank frames.
5. Verify with the smoke test that a GPU frame arrives and the
   compositor GPU identity is reported.

Do not flip the flag before gpui#8: with GPU presentation enabled and
no DMA-BUF import, `bitmap_if_present()` is null and frames go blank.
