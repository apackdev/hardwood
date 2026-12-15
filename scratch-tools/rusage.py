"""What a process has run so far: instructions retired and processor cycles, from proc_pid_rusage (RUSAGE_INFO_V4)."""
import ctypes, struct

_proc = ctypes.CDLL('/usr/lib/libproc.dylib', use_errno=True)

def ran(pid):
    buffer = ctypes.create_string_buffer(16 + 35 * 8)
    if _proc.proc_pid_rusage(pid, 4, ctypes.byref(buffer)) != 0:
        raise OSError(ctypes.get_errno(), 'proc_pid_rusage')
    fields = struct.unpack_from('<35Q', buffer.raw, 16)
    return {'user_ns': fields[0], 'system_ns': fields[1], 'instructions': fields[29], 'cycles': fields[30]}

if __name__ == '__main__':
    import sys, time
    for pid in map(int, sys.argv[1:]):
        one = ran(pid); time.sleep(1.0); two = ran(pid)
        print(pid, {k: two[k] - one[k] for k in one}, 'in a second; so far', two)
