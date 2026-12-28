import UIKit

@MainActor
final class HomeViewController: UITableViewController {
    private let app: Kokofeed
    private let accounts: [[String: Any]]
    private let signedOut: () -> Void
    private var items: [Item] = []
    private var cursors = ""

    init(app: Kokofeed, accounts: [[String: Any]], signedOut: @escaping () -> Void) {
        self.app = app
        self.accounts = accounts
        self.signedOut = signedOut
        super.init(style: .plain)
        navigationItem.rightBarButtonItems = [
            UIBarButtonItem(title: "Post", style: .plain, target: self, action: #selector(compose)),
            UIBarButtonItem(title: "Sign out", style: .plain, target: self, action: #selector(signOut)),
        ]
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.register(PostCell.self, forCellReuseIdentifier: "post")
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 90
        refreshControl = UIRefreshControl()
        refreshControl?.addTarget(self, action: #selector(reload), for: .valueChanged)
        reload()
    }

    @objc private func reload() { Task { await load(more: false) } }

    private func load(more: Bool) async {
        do {
            let home = try jsonObject(try await app.home(cursors: more ? cursors : ""))
            let rows = home["items"] as? [[String: Any]] ?? []
            let fresh = rows.compactMap { row -> Item? in
                guard let account = row["account"] as? String, let post = row["post"] as? [String: Any] else { return nil }
                return Item(account: account, post: post)
            }
            items = more ? items + fresh : fresh
            cursors = (try? jsonText(home["cursors"] ?? [:])) ?? ""
            if let failure = (home["failures"] as? [[String: Any]])?.first?["message"] as? String { show(failure) }
            tableView.reloadData()
        } catch {
            show(plainProblem(error))
        }
        refreshControl?.endRefreshing()
    }

    private func show(_ text: String) {
        let alert = UIAlertController(title: nil, message: text, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        present(alert, animated: true)
    }

    @objc private func signOut() {
        for account in accounts {
            if let id = account["id"] as? String { try? app.removeAccount(id: id) }
        }
        signedOut()
    }

    @objc private func compose() {
        let alert = UIAlertController(title: "New post", message: nil, preferredStyle: .alert)
        alert.addTextField { $0.placeholder = "What's happening?" }
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        alert.addAction(UIAlertAction(title: "Post", style: .default) { [weak self] _ in
            guard let self, let text = alert.textFields?.first?.text?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !text.isEmpty, let id = self.accounts.first?["id"] as? String else { return }
            Task {
                do {
                    _ = try await self.app.publish(account: id, text: text, replyTo: "", contentWarning: "")
                    await self.load(more: false)
                } catch {
                    self.show(plainProblem(error))
                }
            }
        })
        present(alert, animated: true)
    }

    private func act(_ index: Int, _ action: String) {
        let item = items[index]
        Task {
            do {
                let updated = try await app.interact(account: item.account, post: try jsonText(item.post), action: action)
                items[index].post = try jsonObject(updated)
                tableView.reloadRows(at: [IndexPath(row: index, section: 0)], with: .none)
            } catch {
                show(plainProblem(error))
            }
        }
    }

    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { items.count }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "post", for: indexPath)
        if let cell = cell as? PostCell {
            let index = indexPath.row
            cell.show(items[index], onBoost: { [weak self] in
                guard let self else { return }
                self.act(index, self.items[index].boosted ? "unboost" : "boost")
            }, onLike: { [weak self] in
                guard let self else { return }
                self.act(index, self.items[index].liked ? "unlike" : "like")
            })
        }
        if indexPath.row == items.count - 1, !cursors.isEmpty, cursors != "{}" {
            Task { await load(more: true) }
        }
        return cell
    }
}

final class PostCell: UITableViewCell {
    private let header = UILabel()
    private let body = UILabel()
    private let boost = UIButton(type: .system)
    private let like = UIButton(type: .system)
    private var onBoost: () -> Void = {}
    private var onLike: () -> Void = {}

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        header.font = .preferredFont(forTextStyle: .footnote)
        header.textColor = .secondaryLabel
        body.numberOfLines = 0
        boost.addAction(UIAction { [weak self] _ in self?.onBoost() }, for: .touchUpInside)
        like.addAction(UIAction { [weak self] _ in self?.onLike() }, for: .touchUpInside)
        let buttons = UIStackView(arrangedSubviews: [boost, like, UIView()])
        buttons.spacing = 16
        let stack = UIStackView(arrangedSubviews: [header, body, buttons])
        stack.axis = .vertical
        stack.spacing = 4
        stack.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.trailingAnchor),
            stack.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 8),
            stack.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -8),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func show(_ item: Item, onBoost: @escaping () -> Void, onLike: @escaping () -> Void) {
        self.onBoost = onBoost
        self.onLike = onLike
        header.text = "\(item.author)  @\(item.handle)"
        body.text = item.text
        boost.setTitle("boost \(item.boosts)" + (item.boosted ? " *" : ""), for: .normal)
        like.setTitle("like \(item.likes)" + (item.liked ? " *" : ""), for: .normal)
    }
}
