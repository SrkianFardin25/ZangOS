What belongs here: DMA - handing a device a buffer it can read and write
directly, and keeping the CPU's view and the device's view in step.

Linux keeps this in `linux-7.3.10/kernel/dma/`: `direct.c`, `coherent.c`,
`contiguous.c`, `mapping.c`, `swiotlb.c`.

Nothing is here yet: this kernel has no DMA support; the disk driver moves data
through port I/O.
