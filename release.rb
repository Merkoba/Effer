#!/usr/bin/env ruby
require "json"
require "open3"

# 1. Fetch existing GitHub releases (both title and tag name)
stdout, stderr, status = Open3.capture3("gh", "release", "list", "--limit", "1000", "--json", "name,tagName")

if !status.success?
  abort "Error: Failed to fetch releases from GitHub. Make sure 'gh' is installed and authenticated.\n#{stderr}"
end

releases = JSON.parse(stdout)

# 2. Extract numeric versions matching v1, v2, ..., v99, v100 from title (or tag fallback)
versioned = releases.filter_map do |release|
  title = release["name"].to_s.strip
  tag = release["tagName"].to_s.strip
  match = title.match(/\Av(\d+)\z/) || tag.match(/\Av(\d+)\z/)

  if match
    {num: match[1].to_i, title: "v#{match[1].to_i}", tag: tag}
  end
end

if versioned.empty?
  latest = nil
  next_num = 1
else
  latest = versioned.max_by {|r| r[:num]}
  next_num = latest[:num] + 1
end

next_title = "v#{next_num}"

# 3. Determine commit-count tag for HEAD (matching tag.sh)
head_sha_out, _, head_status = Open3.capture3("git", "rev-parse", "HEAD")

if !head_status.success?
  abort "Error: Not a git repository or no commits found."
end

head_sha = head_sha_out.strip
count_out, _, count_status = Open3.capture3("git", "rev-list", "--count", "HEAD")

if !count_status.success?
  abort "Error: Failed to count commits."
end

commit_tag = count_out.strip

# 4. Verify HEAD has new commits since the last release
if !latest.nil?
  if latest[:tag] == commit_tag
    abort "Error: Release #{latest[:title]} already uses tag #{commit_tag}."
  end

  latest_sha_out, _, latest_status = Open3.capture3("git", "rev-parse", "#{latest[:tag]}^{commit}")

  if latest_status.success? && head_sha == latest_sha_out.strip
    abort "Error: No new commits since #{latest[:title]} (tag #{latest[:tag]})."
  end
end

# 5. Check if the commit-count tag already exists locally
existing_tag_out, _, _ = Open3.capture3("git", "tag", "-l", commit_tag)
tag_exists_locally = !existing_tag_out.strip.empty?

if tag_exists_locally
  tag_sha_out, _, _ = Open3.capture3("git", "rev-parse", "#{commit_tag}^{commit}")

  if tag_sha_out.strip != head_sha
    abort "Error: Tag '#{commit_tag}' already exists on a different commit."
  end
end

# 6. Confirm before releasing (skip with -y or --yes)
if latest.nil?
  puts "No existing vN releases found."
else
  puts "Latest release: #{latest[:title]} (tag #{latest[:tag]})"
end

if tag_exists_locally
  puts "Next release:   #{next_title} (reusing existing tag #{commit_tag})"
else
  puts "Next release:   #{next_title} (will create tag #{commit_tag})"
end

auto_yes = ARGV.include?("-y") || ARGV.include?("--yes")

if !auto_yes
  print "Create and publish release #{next_title}? (y/N): "
  answer = STDIN.gets&.strip&.downcase

  if answer != "y" && answer != "yes"
    abort "Aborted."
  end
end

# 7. Create tag if needed and ensure it is pushed to origin
if !tag_exists_locally
  puts "Creating tag #{commit_tag} at current commit..."

  if !system("git", "tag", commit_tag)
    abort "Error: Failed to create git tag '#{commit_tag}'."
  end
end

remote_tag_out, _, _ = Open3.capture3("git", "ls-remote", "--tags", "origin", "refs/tags/#{commit_tag}")

if remote_tag_out.strip.empty?
  puts "Pushing tag #{commit_tag} to origin..."

  if !system("git", "push", "origin", commit_tag)
    abort "Error: Failed to push tag '#{commit_tag}' to origin."
  end
else
  puts "Tag #{commit_tag} already exists on origin."
end

# 8. Create GitHub Release
puts "Creating GitHub Release #{next_title} for tag #{commit_tag}..."
gh_cmd = ["gh", "release", "create", commit_tag, "--title", next_title, "--generate-notes"]

if !latest.nil? && !latest[:tag].empty?
  gh_cmd.push("--notes-start-tag", latest[:tag])
end

if system(*gh_cmd)
  puts "Successfully created GitHub release: #{next_title} (tag #{commit_tag})"
else
  abort "Error: Failed to create GitHub release for '#{next_title}'."
end