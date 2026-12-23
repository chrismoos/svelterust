/// <reference types="svelte" />
/// <reference types="vite/client" />

declare namespace App {
	interface Error {
		message: string;
	}
	interface PageData {}
	interface PageState {}
	interface Locals {}
	interface Platform {}
}

declare module '$app/state' {
	import type { Page, Navigation } from 'svelterust/kit';
	export const page: Page;
	export const navigating: {
		from: Navigation['from'];
		to: Navigation['to'];
		type: Navigation['type'] | null;
		willUnload: boolean | null;
		delta: number | null;
		complete: Promise<void> | null;
	};
	export const updated: { readonly current: boolean; check(): Promise<boolean> };
}

declare module '$app/navigation' {
	import type { BeforeNavigate, OnNavigate, AfterNavigate } from 'svelterust/kit';
	export function goto(
		url: string | URL,
		opts?: {
			replace?: boolean;
			/** @deprecated Use `replace` instead. */
			replaceState?: boolean;
			noScroll?: boolean;
			keepFocus?: boolean;
			invalidateAll?: boolean;
			invalidate?: (string | URL | ((url: URL) => boolean))[];
			state?: App.PageState;
		}
	): Promise<void>;
	export function invalidate(resource: string | URL | ((url: URL) => boolean)): Promise<void>;
	export function invalidateAll(): Promise<void>;
	export function refreshAll(opts?: { includeLoadFunctions?: boolean }): Promise<void>;
	export function preloadData(href: string): Promise<
		{ type: 'loaded'; status: number; data: Record<string, any> } | { type: 'redirect'; location: string }
	>;
	export function preloadCode(pathname: string): Promise<void>;
	export function pushState(url: string | URL, state: App.PageState): void;
	export function replaceState(url: string | URL, state: App.PageState): void;
	export function disableScrollHandling(): void;
	export function beforeNavigate(callback: (navigation: BeforeNavigate) => void): void;
	export function onNavigate(
		callback: (navigation: OnNavigate) => void | (() => void) | Promise<void | (() => void)>
	): void;
	export function afterNavigate(callback: (navigation: AfterNavigate) => void): void;
}

declare module '$app/forms' {
	import type { ActionResult, SubmitFunction } from 'svelterust/kit';
	export function enhance<Success extends Record<string, unknown> | undefined, Failure extends Record<string, unknown> | undefined>(
		form: HTMLFormElement,
		submit?: SubmitFunction<Success, Failure>
	): { destroy(): void };
	export function applyAction<Success extends Record<string, unknown> | undefined, Failure extends Record<string, unknown> | undefined>(
		result: ActionResult<Success, Failure>
	): Promise<void>;
	export function deserialize<Success extends Record<string, unknown> | undefined, Failure extends Record<string, unknown> | undefined>(
		text: string
	): ActionResult<Success, Failure>;
}

declare module '$app/env' {
	export const browser: boolean;
	export const dev: boolean;
	export const building: boolean;
	export const version: string;
}

declare module '$app/paths' {
	export const base: '' | `/${string}`;
	export const assets: '' | `https://${string}` | `http://${string}` | `/${string}`;
	export function resolve(id: string, params?: Record<string, string | undefined>): string;
	export function asset(file: string): string;
	export function match(url: URL | string): Promise<{ id: string; params: Record<string, string> } | null>;
}

declare module '$app/service-worker' {
	// @ts-ignore ServiceWorkerGlobalScope is available when lib includes webworker
	export const self: ServiceWorkerGlobalScope;
}

declare module '$app/manifest' {
	export const immutable: Array<{ path: string }>;
	export const assets: Array<{ path: string }>;
	export const prerendered: Array<{ path: string }>;
	export interface ManifestRoute {
		id: string;
		page: boolean;
		endpoint: boolean;
	}
	export const routes: ManifestRoute[];
}


declare module '$app/server' {
	import type {
		RemoteCommand,
		RemoteForm,
		RemotePrerenderFunction,
		RemoteQueryFunction,
		StandardSchema
	} from 'svelterust/remote';
	import type { ActionFailure, Cookies } from 'svelterust/kit';

	type MaybePromise<T> = T | Promise<T>;
	type SchemaTypes<S> = S extends { readonly '~standard': { readonly types?: infer T } } ? NonNullable<T> : never;
	/** What a schema accepts, which is what the browser passes. */
	type Input<S> = SchemaTypes<S> extends { readonly input: infer I } ? I : unknown;
	/** What a schema produces, which is what the handler receives. */
	type Output<S> = SchemaTypes<S> extends { readonly output: infer O } ? O : unknown;
	type Success<T> = Exclude<Awaited<T>, ActionFailure<any>>;
	type Failure<T> = Extract<Awaited<T>, ActionFailure<any>> extends ActionFailure<infer F> ? F : never;

	/** Builds the issues a form handler passes to `invalid`: `issue.email('Taken')`. */
	type Issue = ((message: string) => { message: string; path: string[] }) & { [field: string]: Issue };

	/** The request a remote function handles, as in SvelteKit. */
	export interface RequestEvent {
		url: URL;
		params: Record<string, string>;
		route: { id: string | null };
		request: Request;
		cookies: Cookies;
		locals: App.Locals;
		platform: App.Platform | undefined;
		fetch: typeof fetch;
		getClientAddress(): string;
		setHeaders(headers: Record<string, string>): void;
		isDataRequest: boolean;
		isSubRequest: boolean;
		isRemoteRequest: boolean;
	}

	export function getRequestEvent(): RequestEvent;

	export function query<T>(fn: () => MaybePromise<T>): RemoteQueryFunction<void, Awaited<T>>;
	export function query<A, T>(schema: 'unchecked', fn: (arg: A) => MaybePromise<T>): RemoteQueryFunction<A, Awaited<T>>;
	export function query<S extends StandardSchema, T>(
		schema: S,
		fn: (arg: Output<S>) => MaybePromise<T>
	): RemoteQueryFunction<Input<S>, Awaited<T>>;
	export namespace query {
		function batch<A, T>(
			schema: 'unchecked',
			fn: (args: A[]) => MaybePromise<(arg: A, index: number) => MaybePromise<T>>
		): RemoteQueryFunction<A, Awaited<T>>;
		function batch<S extends StandardSchema, T>(
			schema: S,
			fn: (args: Output<S>[]) => MaybePromise<(arg: Output<S>, index: number) => MaybePromise<T>>
		): RemoteQueryFunction<Input<S>, Awaited<T>>;
	}

	export function command<T>(fn: () => MaybePromise<T>): RemoteCommand<void, Awaited<T>>;
	export function command<A, T>(schema: 'unchecked', fn: (arg: A) => MaybePromise<T>): RemoteCommand<A, Awaited<T>>;
	export function command<S extends StandardSchema, T>(
		schema: S,
		fn: (arg: Output<S>) => MaybePromise<T>
	): RemoteCommand<Input<S>, Awaited<T>>;

	export function form<T>(fn: () => MaybePromise<T>): RemoteForm<Success<T>, Failure<T>>;
	export function form<T>(
		schema: 'unchecked',
		fn: (data: Record<string, any>, issue: Issue) => MaybePromise<T>
	): RemoteForm<Success<T>, Failure<T>>;
	export function form<S extends StandardSchema, T>(
		schema: S,
		fn: (data: Output<S>, issue: Issue) => MaybePromise<T>
	): RemoteForm<Success<T>, Failure<T>>;

	export function prerender<T>(fn: () => MaybePromise<T>): RemotePrerenderFunction<void, Awaited<T>>;
	export function prerender<A, T>(
		schema: 'unchecked',
		fn: (arg: A) => MaybePromise<T>
	): RemotePrerenderFunction<A, Awaited<T>>;
	export function prerender<S extends StandardSchema, T>(
		schema: S,
		fn: (arg: Output<S>) => MaybePromise<T>
	): RemotePrerenderFunction<Input<S>, Awaited<T>>;
}
