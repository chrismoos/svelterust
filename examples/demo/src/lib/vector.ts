export class Vector {
	constructor(
		public x: number,
		public y: number
	) {}

	length() {
		return Math.hypot(this.x, this.y);
	}
}
