/* ZangOS boot path.

   The BIOS loads sector 0 of the disk image at 0x7C00 and jumps to it in
   16-bit real mode. That sector loads the rest of the image to 0x7E00 and
   jumps there. The second stage opens the A20 gate, loads our GDT, enters
   32-bit protected mode, builds identity page tables, enters 64-bit long
   mode, and calls the Rust kernel entry point kmain. */

.section .boot16, "ax"
.code16
/* How many sectors of payload the image holds. mkimage.py writes the same
   number: 576 KiB fits below the screen at 0xA0000, where a real-mode segment
   can still reach it. */
.set PAYLOAD_SECTORS, 1152
.globl _start
_start:
    cli
    xorw %ax, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss
    movw $0x7C00, %sp
    sti
    movb %dl, boot_drive

    /* Load the payload, which starts at sector 2, to 0x7E00. */
    movw $0x07E0, %ax
    movw %ax, %es
    xorw %bx, %bx
    xorw %cx, %cx
    movb $2, %cl
    xorw %dx, %dx
    movw $PAYLOAD_SECTORS, %si
1:
    testw %si, %si
    jz 3f
    movw $3, %di
2:
    movw $0x0201, %ax
    movb boot_drive, %dl
    int $0x13
    jnc 4f
    xorw %ax, %ax
    movb boot_drive, %dl
    int $0x13
    decw %di
    jnz 2b
    jmp 5f
4:
    /* The offset is 16 bits: after 64 KiB of loading it wraps, so the segment
       moves up by the same 64 KiB instead. */
    addw $512, %bx
    testw %bx, %bx
    jnz 6f
    movw %es, %ax
    addw $0x1000, %ax
    movw %ax, %es
6:
    incb %cl
    cmpb $64, %cl
    jb 7f
    movb $1, %cl
    incb %dh
    cmpb $16, %dh
    jb 7f
    xorb %dh, %dh
    incb %ch
7:
    decw %si
    jmp 1b
3:
    /* Far jump to 0x07E0:0x0000, the second stage. */
    .byte 0xEA
    .word 0x0000
    .word 0x07E0
5:
    cli
    hlt
    jmp 5b

boot_drive:
    .byte 0

    .org 510
    .word 0xAA55

.section .stage2, "ax"
.code16
.globl _stage2
_stage2:
    cli
    xorw %ax, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %ss
    movw $0x7C00, %sp

    /* A20 through the fast gate at port 0x92. */
    inb $0x92, %al
    orb $0x02, %al
    andb $0xFE, %al
    outb %al, $0x92

    /* lgdt [gdt_ptr], encoded by hand: 16-bit addressing, 6-byte pointer. */
    .byte 0x0F, 0x01, 0x16
    .word gdt_ptr

    movl %cr0, %eax
    orl $0x00000001, %eax
    movl %eax, %cr0

    /* Far jump into 32-bit protected mode: 32-bit offset, selector 0x08. */
    .byte 0x66, 0xEA
    .long _start32
    .word 0x08

.align 8
gdt:
    .quad 0x0000000000000000   /* 0x00 null */
    .quad 0x00CF9A000000FFFF   /* 0x08 32-bit code, flat, ring 0 */
    .quad 0x00CF92000000FFFF   /* 0x10 32-bit data, flat, ring 0 */
    .quad 0x00AF9A000000FFFF   /* 0x18 64-bit code, long mode */
    .quad 0x00CF92000000FFFF   /* 0x20 64-bit data */
gdt_end:
gdt_ptr:
    .word gdt_end - gdt - 1
    .long gdt

.code32
.globl _start32
_start32:
    movw $0x10, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %fs
    movw %ax, %gs
    movw %ax, %ss
    movl $0x7C00, %esp

    /* COM1 at 115200 8N1, so the checkpoints below reach the test. */
    movw $0x3F9, %dx
    movb $0x00, %al
    outb %al, %dx
    movw $0x3FB, %dx
    movb $0x80, %al
    outb %al, %dx
    movw $0x3F8, %dx
    movb $0x01, %al
    outb %al, %dx
    movw $0x3F9, %dx
    movb $0x00, %al
    outb %al, %dx
    movw $0x3FB, %dx
    movb $0x03, %al
    outb %al, %dx
    movw $0x3FA, %dx
    movb $0xC7, %al
    outb %al, %dx
    movw $0x3FC, %dx
    movb $0x0B, %al
    outb %al, %dx

    movb $0x50, %al            /* 'P' protected mode reached */
    call putc32

    /* Zero .bss before the page tables are built in it. */
    movl $__bss_start, %edi
    movl $__bss_end, %ecx
    subl %edi, %ecx
    shrl $2, %ecx
    xorl %eax, %eax
    rep stosl

    movb $0x42, %al            /* 'B' .bss cleared */
    call putc32

    /* PML4[0] -> PDPT, PDPT[0] -> PD, PD: 512 * 2 MiB = the first 1 GiB. */
    movl $PML4, %edi
    movl $PDPT, %eax
    orl $0x003, %eax
    movl %eax, 0(%edi)
    movl $0, 4(%edi)

    movl $PDPT, %edi
    movl $PD, %eax
    orl $0x003, %eax
    movl %eax, 0(%edi)
    movl $0, 4(%edi)

    movl $PD, %edi
    movl $0x083, %eax
    movl $512, %ecx
1:
    movl %eax, 0(%edi)
    movl $0, 4(%edi)
    addl $0x200000, %eax
    addl $8, %edi
    loop 1b

    movb $0x4D, %al            /* 'M' page tables built */
    call putc32

    movl $PML4, %eax
    movl %eax, %cr3
    movl %cr4, %eax
    /* PAE, and the two bits that let a program use SSE: without them an
       instruction like movdqu raises an invalid-opcode fault. */
    orl $0x620, %eax
    movl %eax, %cr4
    movl $0xC0000080, %ecx
    rdmsr
    orl $0x100, %eax
    wrmsr
    movl %cr0, %eax
    orl $0x80000001, %eax
    movl %eax, %cr0

    /* Far jump into long mode: selector 0x18. */
    .byte 0xEA
    .long _start64
    .word 0x18

/* al holds the byte to send. */
putc32:
    pushl %edx
    pushl %eax
    movw $0x3FD, %dx
1:
    inb %dx, %al
    testb $0x20, %al
    jz 1b
    popl %eax
    movw $0x3F8, %dx
    outb %al, %dx
    popl %edx
    ret

.code64
.globl _start64
_start64:
    movw $0x20, %ax
    movw %ax, %ds
    movw %ax, %es
    movw %ax, %fs
    movw %ax, %gs
    movw %ax, %ss
    lea __stack_top(%rip), %rsp
    xorl %ebp, %ebp
    call kmain
1:
    cli
    hlt
    jmp 1b
