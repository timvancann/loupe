// README rendering. README content is untrusted: marked's HTML goes through DOMPurify, images
// and embeds are dropped (no remote fetches from the app), and only web and mail links keep an
// href. Clicks on links are handled by the page, which opens them in the system browser.

import { marked } from 'marked';
import DOMPurify from 'dompurify';
import { isWebUrl } from './links';

let hooked = false;

export function renderMarkdown(md: string): string {
	if (!hooked) {
		DOMPurify.addHook('afterSanitizeAttributes', (node) => {
			if (node.tagName === 'A') {
				const href = node.getAttribute('href');
				if (!isWebUrl(href)) node.removeAttribute('href');
				node.removeAttribute('target');
				node.setAttribute('rel', 'noopener noreferrer');
			}
		});
		hooked = true;
	}
	const html = marked.parse(md, { async: false, gfm: true }) as string;
	return DOMPurify.sanitize(html, {
		FORBID_TAGS: ['img', 'picture', 'video', 'audio', 'iframe', 'object', 'embed', 'form', 'input', 'style', 'svg', 'math'],
		FORBID_ATTR: ['style', 'srcset']
	});
}
