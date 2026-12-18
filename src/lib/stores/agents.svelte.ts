import { api, type CodingAgent } from '#lib/api.ts';

export const clients = { codex: 'Codex', claude: 'Claude Code' };
const key = 'loupe.agentPreferences';
export interface Preferences {
	preferred: CodingAgent;
	models: Record<CodingAgent, string>;
	descriptions: boolean;
}

function read(): Preferences {
	let value;
	try { value = JSON.parse(localStorage.getItem(key) ?? '{}'); } catch { value = {}; }
	const model = (agent: CodingAgent) => typeof value?.models?.[agent] === 'string' ? value.models[agent] : '';
	return {
		preferred: value?.preferred === 'claude' ? 'claude' : 'codex',
		models: { claude: model('claude'), codex: model('codex') },
		descriptions: value?.descriptions === true
	};
}

class Agents {
	settingsOpen = $state(false);
	prefs = $state.raw<Preferences>(read());
	installed = $state.raw<CodingAgent[] | null>(null);
	error = $state('');
	private check = 0;

	async refresh() {
		const id = ++this.check;
		this.error = '';
		this.installed = null;
		try {
			const list = await api.agentClients();
			if (id === this.check) this.installed = list;
		} catch (e) {
			if (id === this.check) this.error = String(e);
		}
	}

	save(prefs: Preferences) {
		localStorage.setItem(key, JSON.stringify(prefs));
		this.prefs = prefs;
	}

	choose(available: CodingAgent[]) {
		return available.includes(this.prefs.preferred) ? this.prefs.preferred : available[0];
	}
}

export const agents = new Agents();
