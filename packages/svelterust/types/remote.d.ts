/** A query's result: awaitable, and reactive through `current`, `loading` and `error`. */
export type RemoteQuery<T> = PromiseLike<T> & {
	readonly current: T | undefined;
	readonly error: any;
	readonly loading: boolean;
	/** Fetches the value again. */
	refresh(): Promise<void>;
	/** Replaces the value locally, without a request. */
	set(value: T): void;
	catch<R = never>(onrejected?: ((reason: any) => R | PromiseLike<R>) | null): Promise<T | R>;
	finally(onfinally?: (() => void) | null): Promise<T>;
};

export type RemoteQueryFunction<Arg, T> = [Arg] extends [void] ? () => RemoteQuery<T> : (arg: Arg) => RemoteQuery<T>;

/** A prerender function: like a query, computed once per argument on the server. */
export type RemotePrerenderFunction<Arg, T> = RemoteQueryFunction<Arg, T>;

/**
 * The latest value that the server sent. It stays connected while the page reads it. `for await`
 * receives every value.
 */
export type RemoteLiveQuery<T> = PromiseLike<T> &
	AsyncIterable<T> & {
		readonly current: T | undefined;
		readonly error: any;
		readonly loading: boolean;
		/** `true` once a value has arrived. */
		readonly ready: boolean;
		/** `true` while the stream is connected. */
		readonly connected: boolean;
		/** `true` once the server has ended the stream, or it failed. */
		readonly done: boolean;
		/** Connects again now, also after an error or the end of the stream. */
		reconnect(): Promise<void>;
		catch<R = never>(onrejected?: ((reason: any) => R | PromiseLike<R>) | null): Promise<T | R>;
		finally(onfinally?: (() => void) | null): Promise<T>;
	};

export type RemoteLiveQueryFunction<Arg, T> = [Arg] extends [void]
	? () => RemoteLiveQuery<T>
	: (arg: Arg) => RemoteLiveQuery<T>;

/**
 * A WebSocket to a `socket` remote function. It reconnects after a lost connection, but not after
 * the function returns or fails with `error()`.
 */
export type RemoteSocket<Send, Receive> = AsyncIterable<Receive> & {
	readonly status: 'connecting' | 'open' | 'closed';
	/** `true` while the socket is open. */
	readonly connected: boolean;
	/** The last message from the server. */
	readonly current: Receive | undefined;
	/** The `error()` the socket function failed with: `{ status, message }`. */
	readonly error: { status: number; message: string } | undefined;
	/** Sends a message. Messages sent while connecting go out once the socket opens. */
	send(message: Send): void;
	/** Calls `handler` with every message from the server. Returns a function that stops it. */
	on(handler: (message: Receive) => void): () => void;
	/** Connects again now. */
	reconnect(): void;
	/** Closes the socket for good. */
	close(): void;
};

/** A `socket` remote function. A socket opened while a component initializes closes with it. */
export type RemoteSocketFunction<Arg, Send, Receive> = {
	connect: [Arg] extends [void] ? () => RemoteSocket<Send, Receive> : (arg: Arg) => RemoteSocket<Send, Receive>;
};

/** The promise a command returns. `updates` refreshes queries once the command succeeds. */
export type RemoteCommandResult<T> = Promise<T> & {
	updates(...queries: RemoteQuery<any>[]): Promise<T>;
};

export type RemoteCommand<Arg, T> = [Arg] extends [void]
	? () => RemoteCommandResult<T>
	: (arg: Arg) => RemoteCommandResult<T>;

/** A problem with a field, from `invalid()` in Rust or from a preflight schema. */
export type RemoteFormIssue = { path: (string | number)[]; message: string };

/** One field of a remote form. Nested fields are properties: `fields.address.street`. */
export type RemoteFormField = {
	/**
	 * Attributes for an input of this type. For checkboxes and radio buttons, `value` selects the
	 * option.
	 */
	as(type: string, value?: string): Record<string, any>;
	/** The last submitted value. */
	value(): any;
	/** Replaces the value shown in the input. */
	set(value: any): void;
	/** This field's issues, or `undefined` when it has none. */
	issues(): RemoteFormIssue[] | undefined;
} & { [field: string]: RemoteFormField };

export type RemoteFormFields = {
	/** Every issue of the form, or `undefined`. */
	allIssues(): RemoteFormIssue[] | undefined;
	/** Issues of the form as a whole, or `undefined`. */
	issues(): RemoteFormIssue[] | undefined;
} & { [field: string]: RemoteFormField };

/** A Standard Schema validator, such as one from Valibot or Zod. */
export type StandardSchema = {
	readonly '~standard': {
		readonly version: 1;
		readonly vendor: string;
		readonly validate: (value: unknown) => unknown;
	};
};

/** Spread onto a `<form>`. Works without JavaScript and submits with `fetch` when it can. */
export type RemoteForm<Success, Failure> = {
	readonly method: 'POST';
	readonly action: string;
	/** What the last successful submission returned. */
	readonly result: Success | undefined;
	/** What the last failed submission returned with `fail()`. */
	readonly failure: ([Failure] extends [never] ? never : Failure) | undefined;
	/** How many submissions are in flight. */
	readonly pending: number;
	/** The form's fields, with their submitted values and issues. */
	readonly fields: RemoteFormFields;
	/** A separate instance of this form, with its own result, fields and pending state. */
	for(key: string | number): RemoteForm<Success, Failure>;
	/** A copy that checks the values with `schema` before sending them. */
	preflight(schema: StandardSchema): RemoteForm<Success, Failure>;
	/** Checks the current values with the preflight schema and shows the issues. */
	validate(): Promise<void>;
	/** Attributes for a button that submits its form to this remote form instead. */
	readonly buttonProps: Record<string, any> & { type: 'submit'; formmethod: 'POST'; formaction: string };
	/** A copy of this form that runs `callback` around each enhanced submission. */
	enhance(
		callback: (opts: {
			form: HTMLFormElement;
			data: FormData;
			submit: () => Promise<void>;
		}) => void | Promise<void>
	): RemoteForm<Success, Failure>;
	[attachment: symbol]: (node: HTMLFormElement) => void | (() => void);
};
