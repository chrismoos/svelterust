// The server validates with the schema of the same name before it calls the Rust function.
import * as v from 'valibot';

export const sign = v.object({
	name: v.pipe(v.string(), v.trim(), v.minLength(1, 'Enter your name.')),
	message: v.pipe(v.string(), v.trim(), v.minLength(1, 'Write a message.'))
});

export const shout = v.pipe(v.string(), v.trim(), v.minLength(1, 'Say something.'), v.toUpperCase());
