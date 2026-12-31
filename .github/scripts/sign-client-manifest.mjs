// The whole-app archives have stable, unversioned names for the download UI,
// unlike `nsh update-manifest`'s required <name>-<version>-<platform> names.
// Sign client-updates.py's exact bytes, using nsh-updater 0.12's framing.
import { createPrivateKey, createPublicKey, sign, verify } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';

const publicKey = JSON.parse(process.env.ANSER_NSH_TRUST).manifest;
const seed = Buffer.from(process.env.NSH_MANIFEST_KEY.trim(), 'base64');
if (seed.length !== 32) throw Error('Expected an NSH Ed25519 seed');
const privateKey = createPrivateKey({
  // RFC 8410, Ed25519 PrivateKeyInfo with a 32-byte seed
  key: Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), seed]),
  type: 'pkcs8', format: 'der',
});
const pinned = createPublicKey({
  key: { kty: 'OKP', crv: 'Ed25519', x: Buffer.from(publicKey, 'base64').toString('base64url') },
  format: 'jwk',
});
const bytes = Buffer.concat([Buffer.from('nsh-updater-manifest\0'), readFileSync('dist/latest.json')]);
const signature = sign(null, bytes, privateKey);
if (!verify(null, bytes, pinned, signature)) throw Error('NSH manifest public key mismatch');
writeFileSync('dist/latest.json.sig', signature.toString('base64') + '\n');
