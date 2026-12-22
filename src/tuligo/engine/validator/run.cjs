// Offline. Deliberately provide no URI resolver, local or remote.
const fs = require('node:fs');
const validator = require('./index.js');
validator.validateBytes(new Uint8Array(fs.readFileSync(process.argv[2])), {
  uri:'model.glb', maxIssues:256, writeTimestamp:false
}).then(report => process.stdout.write(JSON.stringify(report)))
.catch(e => { console.error(String(e)); process.exitCode=1; });
