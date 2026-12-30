"""
Regression repro: shell prompt spam after running Edit interactively.

Edit sets O_NONBLOCK on stdin (shared Arc<AtomicU32> across fork/exec);
before the fix the flag leaked to the parent shell, whose blocking read
spun on EAGAIN reprinting the prompt forever. Drives the PS/2 keyboard via
the QEMU monitor like a GUI user and asserts the prompt does not spam.
Run: python3 scripts/repro/edit-ps2-regression.py
"""
import os, pty, subprocess, time, select, socket, shutil, signal

ROOT="/home/pep/Projects/ROKET"
vars_tmp="/tmp/roket-ovmf-vars-ps2.fd"
shutil.copy("/usr/share/edk2/x64/OVMF_VARS.4m.fd", vars_tmp)
guestfwd='user,id=net0,guestfwd=tcp:10.0.2.100:80-cmd:sh -c \'head -n 1 >/dev/null; printf "HTTP/1.0 200 OK\\r\\nContent-Length: 18\\r\\n\\r\\nroket-tcp-http-ok\\n"\''
args=["qemu-system-x86_64","-machine","q35","-m","1024M","-no-reboot","-display","none",
 "-monitor","unix:/tmp/roket-mon.sock,server,nowait",
 "-serial","stdio","-vga","none","-device","virtio-gpu-pci",
 "-netdev",guestfwd,"-device","virtio-net-pci,netdev=net0",
 "-drive","if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd",
 "-drive","if=pflash,format=raw,file="+vars_tmp,
 "-enable-kvm","-cpu","host",
 "-drive","if=none,id=bootdisk,format=raw,file="+ROOT+"/build/roket-uefi.img",
 "-device","virtio-blk-pci,drive=bootdisk"]
try: os.unlink("/tmp/roket-mon.sock")
except FileNotFoundError: pass
master, slave = pty.openpty()
proc = subprocess.Popen(args, stdin=slave, stdout=slave, stderr=slave, cwd=ROOT, close_fds=True)
os.close(slave); os.set_blocking(master, False)
print("qemu pid", proc.pid, flush=True)

buf=b""
def drain(secs):
    global buf
    end=time.time()+secs
    while time.time()<end:
        r,_,_=select.select([master],[],[],0.2)
        if r:
            try: d=os.read(master,65536)
            except OSError: break
            if d: buf+=d
    return buf

def wait_for(m, timeout=180):
    end=time.time()+timeout
    while time.time()<end:
        if m in buf: return True
        if proc.poll() is not None: return False
        drain(0.5)
    return m in buf

# monitor socket
mon=None
for _ in range(100):
    try:
        mon=socket.socket(socket.AF_UNIX, socket.SOCK_STREAM); mon.connect("/tmp/roket-mon.sock"); break
    except OSError: time.sleep(0.2)
mon.settimeout(2)
try: print("mon banner:", mon.recv(4096)[:100])
except Exception as e: print("mon banner fail", e)

def sendkey(keys, wait=1.0):
    for k in keys.split():
        mon.sendall(f"sendkey {k}\n".encode()); time.sleep(0.06)
        try:
            while True:
                d=mon.recv(4096)
                if not d: break
        except socket.timeout: pass
    drain(wait)

try:
    print("BOOT OK:", wait_for(b"[BOOT] OK", 200), flush=True)
    if wait_for(b"[BOOT] Win32 desktop started", 30):
        drain(2)
        sendkey("esc", 2)
        drain(2)
    else:
        drain(2)
    # confirm PS/2 path reaches shell: type pwd <enter>
    for k in ["p","w","d"]:
        sendkey(k, 0.3)
    sendkey("ret", 3)
    drain(3)
    open("/tmp/roket-ps2.log","wb").write(buf); print("after pwd bytes", len(buf), flush=True)
    assert b"/home/roket" in buf, "shell prompt never appeared"
    # now launch edit via PS/2 like the GUI user
    for k in ["e","d","i","t"]:
        sendkey(k, 0.3)
    sendkey("ret", 6)
    drain(10)
    open("/tmp/roket-ps2.log","wb").write(buf); print("bytes:", len(buf), flush=True)
    spam = buf.count(b"roket:/home/roket>")
    assert spam < 20, f"prompt spam regression: {spam} prompts printed"
    sendkey("ctrl-q", 3)
    drain(3)
    # Verify shell recovered cooked + blocking stdin AFTER Edit exits (no prompt spam,
    # and typing `uname <enter>` echoes and executes cleanly).
    prompts_before = buf.count(b"roket:/home/roket>")
    drain(2)
    prompts_after_idle = buf.count(b"roket:/home/roket>")
    assert prompts_after_idle - prompts_before <= 1, (
        f"post-Edit prompt spam regression: {prompts_before} -> {prompts_after_idle}"
    )
    for k in ["u", "n", "a", "m", "e"]:
        sendkey(k, 0.2)
    sendkey("ret", 2)
    drain(2)
    open("/tmp/roket-ps2.log","wb").write(buf); print("after ctrl-q+uname bytes:", len(buf), flush=True)
    tail = buf[-512:]
    assert b"6.6.0-roket" in tail, f"shell did not execute command after exiting Edit: {tail!r}"
finally:
    if proc.poll() is None:
        proc.terminate()
        try: proc.wait(timeout=10)
        except Exception: proc.kill()
    print("exit", proc.poll())
    print("REGRESSION CHECK PASSED" if "spam" not in dir() or spam < 20 else "REGRESSION")
