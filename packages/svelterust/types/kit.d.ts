// Also used as the types of `@sveltejs/kit` in a SvelteRust app.

export interface HttpError {
	status: number;
	body: App.Error;
}

export interface Redirect {
	status: 300 | 301 | 302 | 303 | 304 | 305 | 306 | 307 | 308;
	location: string;
}

export interface ActionFailure<T = undefined> {
	status: number;
	data: T;
}

export function error(status: number, body?: App.Error | string): never;
export function isHttpError<T extends number>(e: unknown, status?: T): e is HttpError & { status: T };
export function redirect(status: 300 | 301 | 302 | 303 | 304 | 305 | 306 | 307 | 308 | ({} & number), location: string | URL): never;
export function isRedirect(e: unknown): e is Redirect;
export function fail<T = undefined>(status: number, data?: T): ActionFailure<T>;
export function isActionFailure(e: unknown): e is ActionFailure;
/** Rejects a remote form's input from its handler, with issues from its `issue` argument or messages. */
export function invalid(...issues: (string | { message: string; path?: (string | number)[] })[]): never;
export function json(data: any, init?: ResponseInit): Response;
export function text(body: string, init?: ResponseInit): Response;
export const VERSION: string;

export type MaybePromise<T> = T | Promise<T>;

export interface CookieSerializeOptions {
	path: string;
	domain?: string;
	maxAge?: number;
	expires?: Date;
	httpOnly?: boolean;
	secure?: boolean;
	sameSite?: 'strict' | 'lax' | 'none';
}

/** The cookies of a remote function's request. */
export interface Cookies {
	get(name: string): string | undefined;
	getAll(): { name: string; value: string }[];
	set(name: string, value: string, opts: CookieSerializeOptions): void;
	delete(name: string, opts: CookieSerializeOptions): void;
	serialize(name: string, value: string, opts: CookieSerializeOptions): string;
}

export interface RouteDefinition {
	id: string | null;
}

export interface LoadEvent<
	Params extends Record<string, string> = Record<string, string>,
	Data extends Record<string, unknown> | null = Record<string, any> | null,
	ParentData extends Record<string, unknown> = Record<string, any>,
	RouteId extends string | null = string | null
> {
	fetch: typeof fetch;
	data: Data;
	params: Params;
	route: { id: RouteId };
	url: URL;
	setHeaders(headers: Record<string, string>): void;
	parent(): Promise<ParentData>;
	depends(...deps: Array<`${string}:${string}`>): void;
	untrack<T>(fn: () => T): T;
}

export type Load<
	Params extends Record<string, string> = Record<string, string>,
	InputData extends Record<string, unknown> | null = Record<string, any> | null,
	ParentData extends Record<string, unknown> = Record<string, any>,
	OutputData extends Record<string, unknown> | void = Record<string, any> | void,
	RouteId extends string | null = string | null
> = (event: LoadEvent<Params, InputData, ParentData, RouteId>) => MaybePromise<OutputData>;

export interface NavigationTarget {
	params: Record<string, string> | null;
	route: { id: string | null };
	url: URL;
}

export type NavigationType = 'enter' | 'form' | 'leave' | 'link' | 'goto' | 'popstate';

export interface Navigation {
	from: NavigationTarget | null;
	to: NavigationTarget | null;
	type: Exclude<NavigationType, 'enter'>;
	willUnload: boolean;
	delta?: number;
	complete: Promise<void>;
}

export interface BeforeNavigate extends Navigation {
	cancel(): void;
}

export interface OnNavigate extends Navigation {
	type: Exclude<NavigationType, 'enter' | 'leave'>;
	willUnload: false;
}

export interface AfterNavigate extends Omit<Navigation, 'type'> {
	type: Exclude<NavigationType, 'leave'>;
	willUnload: false;
}

export interface Page<Params extends Record<string, string> = Record<string, string>, RouteId extends string | null = string | null> {
	url: URL;
	params: Params;
	route: { id: RouteId };
	status: number;
	error: App.Error | null;
	data: App.PageData & Record<string, any>;
	state: App.PageState;
	form: any;
}

export type ActionResult<Success extends Record<string, unknown> | undefined = Record<string, any>, Failure extends Record<string, unknown> | undefined = Record<string, any>> =
	| { type: 'success'; status: number; data?: Success }
	| { type: 'failure'; status: number; data?: Failure }
	| { type: 'redirect'; status: number; location: string }
	| { type: 'error'; status?: number; error: any };

export type SubmitFunction<Success extends Record<string, unknown> | undefined = Record<string, any>, Failure extends Record<string, unknown> | undefined = Record<string, any>> = (input: {
	action: URL;
	formData: FormData;
	formElement: HTMLFormElement;
	controller: AbortController;
	submitter: HTMLElement | null;
	cancel(): void;
}) => MaybePromise<
	| void
	| ((opts: {
			formData: FormData;
			formElement: HTMLFormElement;
			action: URL;
			result: ActionResult<Success, Failure>;
			update(options?: { reset?: boolean; invalidateAll?: boolean }): Promise<void>;
	  }) => MaybePromise<void>)
>;

export interface Snapshot<T = any> {
	capture: () => T;
	restore: (snapshot: T) => void;
}

export type ParamMatcher = (param: string) => boolean;

export type Reroute = (event: { url: URL; fetch: typeof fetch }) => MaybePromise<void | string>;

export type HandleClientError = (input: {
	error: unknown;
	event: NavigationEvent;
	status: number;
	message: string;
}) => MaybePromise<void | App.Error>;

export type ClientInit = () => MaybePromise<void>;

export interface NavigationEvent<Params extends Record<string, string> = Record<string, string>, RouteId extends string | null = string | null> {
	params: Params;
	route: { id: RouteId };
	url: URL;
}
