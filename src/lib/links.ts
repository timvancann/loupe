// Links from manifest YAML and README files are untrusted. Only web and mail links get an
// href (the same rule as the backend's open_url check); anything else renders as text.

export function isWebUrl(url: string | null | undefined): url is string {
	if (!url) return false;
	return /^(https?:\/\/|mailto:)/i.test(url.trim()) && !/[\u0000-\u001f\u007f]/.test(url);
}

/** A plain address: no scheme, spaces, or characters that would change a mailto: link. */
export function isEmail(s: string | null | undefined): s is string {
	return !!s && /^[^\s@:/?#&<>"']+@[^\s@:/?#&<>"']+\.[^\s@:/?#&<>"']+$/.test(s.trim());
}
