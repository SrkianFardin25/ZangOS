What belongs here: the ring a program shares with the kernel so it can queue I/O without a system call per request.

Linux keeps this in `linux-7.3.10/io_uring/`: `io_uring.c`, `rw.c`, `net.c`, `poll.c`, `timeout.c`, `cancel.c`, `uring_cmd.c`.

Nothing is here yet.
