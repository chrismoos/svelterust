declare global {
	namespace App {
		interface Error {
			message: string;
			id?: string;
		}
		interface PageState {
			selected?: string;
		}
	}
}

export {};
