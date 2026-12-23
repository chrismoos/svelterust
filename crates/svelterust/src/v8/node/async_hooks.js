// Hooks never fire. The adapter's stand-in provides `AsyncLocalStorage`.
export function createHook() {
	return {
		enable() {
			return this;
		},
		disable() {
			return this;
		}
	};
}
export const executionAsyncId = () => 0;
export const triggerAsyncId = () => 0;
export const executionAsyncResource = () => ({});
export default { createHook, executionAsyncId, triggerAsyncId, executionAsyncResource };
