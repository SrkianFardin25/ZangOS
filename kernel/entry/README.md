# kernel/entry

System call and interrupt entry: the assembly stubs that save a program's registers and hand them to the kernel, and the table that says which call is which. Linux keeps this in `linux-7.3.10/kernel/entry/`; here the stubs live in `arch/x86_64/entry/` and the generic part - the call table and the argument rules - belongs here.
