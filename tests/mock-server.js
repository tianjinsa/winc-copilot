// Test-only stdio bridge. The test process is the mock CLS, connected
// through a unique local named pipe. No GitHub account or network required.
const net = require('node:net');
if (process.argv[2] !== '--stdio' || !process.env.WINC_MOCK_PIPE) process.exit(2);
const socket=net.connect(process.env.WINC_MOCK_PIPE);
process.stdin.pipe(socket).pipe(process.stdout);
socket.on('error',()=>process.exit(1));
socket.on('close',()=>process.exit(0));
