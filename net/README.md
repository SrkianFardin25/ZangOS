What belongs here: the socket layer itself: the socket object, the protocol switch and the address-family registry.

Linux keeps this in `linux-7.3.10/net/`: `socket.c`, `sysctl_net.c`, `devres.c`, `compat.c`, with the protocol stacks in the folders beside it (`core/`, `ipv4/`, `ipv6/`, `unix/`).

Nothing is here yet.
