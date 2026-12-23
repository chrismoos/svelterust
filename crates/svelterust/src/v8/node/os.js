// The adapter's stand-in adds the rest.
export const EOL = '\n';
export const platform = () => globalThis.process.platform;
export const arch = () => globalThis.process.arch;
export const type = () => (globalThis.process.platform === 'darwin' ? 'Darwin' : globalThis.process.platform === 'win32' ? 'Windows_NT' : 'Linux');
export const release = () => '';
export const tmpdir = () => globalThis.process.env.TMPDIR || '/tmp';
export const homedir = () => globalThis.process.env.HOME || '/';
export const endianness = () => 'LE';
export default { EOL, platform, arch, type, release, tmpdir, homedir, endianness };
