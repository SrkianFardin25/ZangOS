#!/usr/bin/env python3
"""Builds ZangOS-Developer-Manual.pdf from the numbered Markdown files here.

Needs python3-markdown, weasyprint, and the Liberation and DejaVu fonts.
A line such as @@BOOT@@ in the Markdown is replaced by the diagram of that name.

Usage: python3 Documentation/developer-manual/build.py
"""

import html
import re
from pathlib import Path

import markdown
from weasyprint import HTML

HERE = Path(__file__).resolve().parent
W="#ffffff";G="#8a8a8a"
def T(x,y,s,sz=12,a="middle",mono=False,b=False,c=W):
    return f'<text x="{x}" y="{y}" font-size="{sz}" text-anchor="{a}" fill="{c}" font-family="{"DejaVu Sans Mono" if mono else "Liberation Sans"}" font-weight="{"bold" if b else "normal"}">{html.escape(s)}</text>'
def B(x,y,w,h,t,s="",dash=False,fill="#141414"):
    o=f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="4" fill="{fill}" stroke="{W}" stroke-width="1.2" {"stroke-dasharray=\'5 4\'" if dash else ""}/>'
    cy=y+h/2
    return o+(T(x+w/2,cy-3,t,12,b=True)+T(x+w/2,cy+13,s,10.5) if s else T(x+w/2,cy+4,t,12,b=True))
def A(x1,y1,x2,y2,l="",lx=0,ly=0):
    import math
    a=math.atan2(y2-y1,x2-x1);p=[(x2-8*math.cos(a+d),y2-8*math.sin(a+d)) for d in(.42,-.42)]
    return f'<line x1="{x1}" y1="{y1}" x2="{x2-5*math.cos(a)}" y2="{y2-5*math.sin(a)}" stroke="{W}" stroke-width="1.4"/><polygon points="{x2},{y2} {p[0][0]},{p[0][1]} {p[1][0]},{p[1][1]}" fill="{W}"/>'+(T(lx or (x1+x2)/2,ly or (y1+y2)/2-6,l,10.5) if l else "")
def fig(w,h,body,cap): return f'<figure><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="100%">{body}</svg><figcaption>{cap}</figcaption></figure>'
D={}
b="";xs=[("BIOS","16-bit"),("Boot sector","0x7C00"),("Second stage","0x7E00"),("Long mode","64-bit"),("kmain","Rust")]
for i,(t,s) in enumerate(xs):
    b+=B(4+i*132,10,108,46,t,s)
    if i<4:b+=A(112+i*132,33,136+i*132,33)
D["BOOT"]=fig(640,66,b,"From power-on to Rust.")
rows=[("0x00007C00","Kernel image: boot sector, code, constants","102,400 bytes at most, boot sector included"),("0x000B8000","Text screen","80 x 25 cells"),("0x00400000","Program window (in a process)","8 MiB, private to each process"),("0x00C00000","Kernel zeroed data","two 4 MiB file buffers, tables, pipes, process stacks"),("0x0141E000","Kernel stack","64 KiB, ends at 0x0142E000"),("0x01800000","Process memory","96 MiB: windows and page tables"),("0x07800000","Not used by the allocator","8 MiB, to the end of 128 MiB")]
b=""
for i,(a,t,s) in enumerate(rows): b+=T(118,24+i*44,a,11,"end",True)+B(130,6+i*44,470,40,t,s,dash=i==6)
D["MEM"]=fig(640,316,b,"Memory as the kernel uses it, low addresses first. Not to scale.")
b="";xs=[("Program","ring 3"),("syscall_entry","saves registers"),("dispatch","matches number"),("The call","fs, process, tty")]
for i,(t,s) in enumerate(xs):
    b+=B(6+i*162,10,130,46,t,s)
    if i<3:b+=A(136+i*162,33,168+i*162,33)
b+=f'<polyline points="557,56 557,84 71,84" fill="none" stroke="{W}" stroke-width="1.4"/>'+A(71,84,71,57)+T(314,79,"result in rax, back through resume_user and sysretq",10.5)
D["SYSCALL"]=fig(640,96,b,"The life of a system call.")
b=B(250,8,140,44,"Running","one at a time")+B(250,112,140,44,"Ready","waiting its turn")+B(20,60,140,44,"Waiting","child, pipe, sleep")+B(480,8,140,44,"Exited","until wait4 collects it")+B(480,112,140,44,"Stopped","Ctrl-Z")
b+=A(300,52,300,112,"timer",278,86)+A(340,112,340,52,"picked",364,86)+A(250,36,160,72,"blocks",198,42)+A(160,94,250,130,"woken",196,128)+A(390,30,480,30,"exit")+A(385,52,480,116,"stop",448,82)+A(480,140,390,140,"continue",435,156)
D["STATES"]=fig(640,166,b,"What can happen to a process.")
b="";xs=[("1. Room to grow","image size, names, entries"),("2. Survive programs","pointer checks, SIGSEGV, FPU"),("3. Real memory","4 KiB pages, mmap, copy-on-write")]
for i,(t,q) in enumerate(xs):
    b+=B(170,6+i*62,300,44,t,q)
    if i<2:b+=A(320,50+i*62,320,68+i*62)
ys=[("Dynamic linking","musl, then glibc"),("Networking","e1000, TCP, sockets"),("Framebuffer","pixels, font, mouse"),("UEFI, more CPUs","and benchmarks")]
for i,(t,q) in enumerate(ys):
    x=6+i*161;b+=B(x,212,145,44,t,q)+A(230+i*60,174,x+72,212)
b+=B(222,292,196,44,"Windows","needs sockets and pixels")+A(239,256,290,292)+A(400,256,350,292)
D["ROAD"]=fig(640,342,b,"Do the numbered steps in order. The four below them can then go in any order, or side by side.")
def stack(rows,cap):
    b=""
    for i,(t,s,d) in enumerate(rows):
        b+=B(90,6+i*56,460,42,t,s,dash=d)
        if i<len(rows)-1:b+=A(320,48+i*56,320,62+i*56)
    return fig(640,len(rows)*56,b,cap)
D["MM"]=stack([("Regions","what each process should have: ranges, protection, file",0),("Page tables","what is mapped right now, one 4 KiB page at a time",0),("Physical frames","who owns each 4 KiB of real memory, with a count",0)],"Each layer uses only the one below it.")
D["NET"]=stack([("Program","busybox wget, or your own",0),("Sockets","socket, connect, read, write, poll",0),("TCP, UDP, ICMP","ports, streams, ping",0),("IPv4 and ARP","addresses, routes, checksums",0),("e1000 driver","descriptor rings, interrupts",0),("PCI","finding the card and its registers",0)],"The network stack, top to bottom.")
D["GUI"]=stack([("Programs","terminal, clock, editor",0),("Toolkit","text, buttons, layout: a user library",0),("Compositor","windows, focus, drawing: a user program",0),("Kernel interfaces","/dev/fb0, /dev/input, shared memory, Unix sockets",0),("Hardware","framebuffer, keyboard, mouse",0)],"Only the kernel interfaces layer and below belong in the kernel.")
D["PLANNED"]='<p class="planned"><b>PLANNED</b> Design only. None of this is in the repository yet.</p>'
src="\n\n".join(p.read_text() for p in sorted(HERE.glob("[0-9]-*.md")))
src=re.sub(r"@@(\w+)@@",lambda m:"\n"+D[m[1]]+"\n",src)
body=markdown.markdown(src,extensions=["tables","fenced_code","attr_list","md_in_html"])
body=re.sub(r"<table>(.*?)</table>",lambda m:("<table class=keep>" if m[1].count("<tr>")<10 else "<table>")+m[1]+"</table>",body,flags=re.S)
toc=[];n=[0];app=[False]
def h1(m):
    at,t=m[1],m[2]
    if "part" in at:
        app[0]="Append" in t
        if app[0]: n[0]=0
        i=f"p{len(toc)}";toc.append(("part",i,t));return f'<h1 class="part" id="{i}">{t}</h1>'
    n[0]+=1;num=chr(64+n[0]) if app[0] else str(n[0])
    i=f"c{len(toc)}";toc.append(("ch",i,f"{num}. {t}"));return f'<h1 class="ch" id="{i}"><span>{num}</span> {t}</h1>'
body=re.sub(r"<h1([^>]*)>(.*?)</h1>",h1,body)
tochtml="".join(f'<li class="{k}"><a href="#{i}">{t}</a></li>' for k,i,t in toc)
css='''
@page{size:A4;margin:21mm 19mm 20mm;background:#000;@bottom-left{content:"ZangOS Developer's Manual";color:#b8b8b8;font:9pt "Liberation Sans"}@bottom-right{content:counter(page);color:#fff;font:10pt "Liberation Sans"}}
@page cover{@bottom-left{content:none}@bottom-right{content:none}}
html{background:#000;color:#fff;font:11pt/1.55 "Liberation Sans",sans-serif}
a{color:#fff;text-decoration:none}p{margin:0 0 3mm;orphans:3;widows:3}
.cover{page:cover;height:240mm;break-after:page}.cover .t{font-size:58pt;font-weight:bold;padding-top:72mm;line-height:1}.cover .s{font-size:23pt;margin-top:5mm}.cover .d{margin-top:14mm;font-size:12.5pt;width:125mm;line-height:1.6}.cover .m{margin-top:46mm;font-size:10.5pt;color:#d0d0d0}
h1{font-size:23pt;line-height:1.2;margin:0 0 6mm;bookmark-level:2}h1.ch{break-before:page;border-bottom:1.5pt solid #fff;padding-bottom:3mm}h1.ch span{margin-right:3mm}
h1.part{break-before:page;font-size:32pt;padding-top:90mm;bookmark-level:1}
h2{font-size:15pt;margin:7mm 0 2.5mm;break-after:avoid;bookmark-level:3}
ul,ol{margin:0 0 3mm;padding-left:6mm}li{margin-bottom:1.3mm}
code{font-family:"DejaVu Sans Mono";font-size:.84em;font-variant-ligatures:none}
pre{background:#141414;border:.7pt solid #777;border-radius:2mm;padding:3mm 4mm;margin:2mm 0 4mm;font-size:9.6pt;line-height:1.45;white-space:pre-wrap;break-inside:avoid}pre code{font-size:9pt}
table{width:100%;border-collapse:collapse;margin:2mm 0 5mm;font-size:10pt;line-height:1.4}th{text-align:left;border-bottom:1.3pt solid #fff;padding:1.6mm 2.5mm 1.6mm 0}td{border-bottom:.5pt solid #666;padding:1.6mm 2.5mm 1.6mm 0;vertical-align:top}tr{break-inside:avoid}thead{display:table-header-group}td code{overflow-wrap:anywhere}
blockquote{border:1pt solid #fff;border-radius:2mm;margin:4mm 0;padding:3mm 4mm;break-inside:avoid}blockquote p{margin:0}
table.keep{break-inside:avoid}figure{margin:3mm 0 5mm;break-inside:avoid}figcaption{font-size:9.5pt;color:#d0d0d0;margin-top:1.5mm}
.planned{border:1pt dashed #fff;border-radius:2mm;padding:2mm 4mm;margin-bottom:5mm}.planned b{margin-right:3mm;letter-spacing:.5pt}
.toc h1{bookmark-level:1}.toc ul{list-style:none;padding:0;margin:0}.toc li{margin:0;padding:.2mm 0;line-height:1.42}.toc li.part{font-weight:bold;margin-top:2.4mm;font-size:12pt}.toc li.ch{padding-left:6mm}.toc a::after{content:leader(".") target-counter(attr(href),page)}
'''
cover='''<div class="cover"><div class="t">ZangOS</div><div class="s">Developer's Manual</div><div class="d">What the system is, how it works inside, how to change it, and how to take it further: real memory management, dynamic linking, networking and a graphical interface.</div><div class="m">Describes ZangOS 0.1 at commit d43bf4f, 22 December 2026</div></div>'''
page = f'<!doctype html><html lang="en"><head><meta charset="utf-8"><title>ZangOS Developer\'s Manual</title><style>{css}</style></head><body>{cover}<div class="toc"><h1>Contents</h1><ul>{tochtml}</ul></div>{body}</body></html>'
HTML(string=page).write_pdf(HERE / "ZangOS-Developer-Manual.pdf")
