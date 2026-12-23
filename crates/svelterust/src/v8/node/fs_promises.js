import { promises } from 'node:fs';
export const { readFile, writeFile, appendFile, stat, lstat, access, readdir, mkdir, rm, unlink, rmdir, rename, copyFile, realpath } = promises;
export default promises;
