// The shims complete `process` after this module loads, so members are read when they are called.
/** @type {any} */
const proc = globalThis.process;

export default proc;
export const env = proc.env;
export const argv = proc.argv;
export const platform = proc.platform;
export const versions = proc.versions;
export const nextTick = (/** @type {any[]} */ ...args) => proc.nextTick(...args);
export const emitWarning = (/** @type {any[]} */ ...args) => proc.emitWarning(...args);
export const memoryUsage = () => proc.memoryUsage();
export const uptime = () => proc.uptime();
export const cpuUsage = () => proc.cpuUsage();
export const on = (/** @type {any[]} */ ...args) => proc.on(...args);
export const once = (/** @type {any[]} */ ...args) => proc.once(...args);
export const off = (/** @type {any[]} */ ...args) => proc.off(...args);
export const emit = (/** @type {any[]} */ ...args) => proc.emit(...args);
